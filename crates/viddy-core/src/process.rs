//! Running a program with its output read line by line, stoppable from
//! another thread.

use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Shared with whoever may stop the job.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
pub struct Finished {
    pub ok: bool,
    pub cancelled: bool,
    /// The end of what it wrote to stderr.
    pub errors: String,
}

/// Whether `cmd` runs well within `limit`; else why not. For trying out what
/// a driver may answer late, or never.
pub fn try_out(cmd: Command, limit: Duration) -> Result<(), String> {
    said(cmd, limit).map(drop)
}

/// The same, with what it said on stderr (its end, if that is long).
pub fn said(cmd: Command, limit: Duration) -> Result<String, String> {
    let cancel = Cancel::default();
    let (over, wait) = std::sync::mpsc::channel::<()>();
    let timer = {
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            use std::sync::mpsc::RecvTimeoutError::Timeout;
            if wait.recv_timeout(limit) == Err(Timeout) {
                cancel.cancel();
            }
        })
    };
    let r = run(cmd, &cancel, |_| {});
    drop(over);
    let _ = timer.join();
    match r {
        Ok(f) if f.ok => Ok(f.errors),
        Ok(_) if cancel.is_cancelled() => Err(format!("no answer in {} s", limit.as_secs())),
        Ok(f) => Err(f.errors.trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Runs `cmd`, handing each line of its stdout to `line`. Stopped, it is
/// asked to end (SIGTERM, which ffmpeg and yt-dlp tidy up on), then made to.
pub fn run(
    mut cmd: Command,
    cancel: &Cancel,
    mut line: impl FnMut(&str),
) -> std::io::Result<Finished> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A group of its own: yt-dlp runs ffmpeg, which has to stop too.
        cmd.process_group(0);
        // Killed or crashed, Viddy leaves nothing running behind (this
        // thread, which the signal goes by, waits for the program below).
        #[cfg(any(target_os = "linux", target_os = "android"))]
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stderr = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut tail = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = stderr.read(&mut buf) {
            tail.extend_from_slice(&buf[..n]);
            if tail.len() > 32_768 {
                tail.drain(..tail.len() - 16_384);
            }
        }
        String::from_utf8_lossy(&tail).into_owned()
    });
    let done = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (cancel, done, pid) = (cancel.clone(), done.clone(), child.id());
        std::thread::spawn(move || {
            while !cancel.is_cancelled() {
                if done.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            stop(pid, false);
            for _ in 0..60 {
                if done.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            stop(pid, true);
        })
    };
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => line(String::from_utf8_lossy(&buf).trim_end()),
        }
    }
    let status = child.wait()?;
    done.store(true, Ordering::Relaxed);
    let _ = watcher.join();
    Ok(Finished {
        ok: status.success() && !cancel.is_cancelled(),
        cancelled: cancel.is_cancelled(),
        errors: errors.join().unwrap_or_default(),
    })
}

fn stop(pid: u32, hard: bool) {
    #[cfg(unix)]
    unsafe {
        libc::kill(
            -(pid as i32),
            if hard { libc::SIGKILL } else { libc::SIGTERM },
        );
    }
    #[cfg(not(unix))]
    let _ = (pid, hard);
}

/// The line of an error output worth showing: yt-dlp's `ERROR:`, else the
/// last one that says something.
pub fn reason(errors: &str) -> String {
    let line = errors
        .lines()
        .rev()
        .find(|l| l.starts_with("ERROR:"))
        .or_else(|| {
            errors.lines().rev().find(|l| {
                let l = l.trim();
                !l.is_empty() && !l.starts_with("Conversion failed") && !l.starts_with("WARNING")
            })
        })
        .unwrap_or("it stopped without saying why");
    let line = line.trim_start_matches("ERROR:").trim();
    // (ffmpeg's "[libx264 @ 0x55d0…] ".)
    match line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
        Some((_, rest)) if line.contains(" @ 0x") => rest.to_string(),
        _ => line.to_string(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn trying_out_ends() {
        let sh = |c: &str| {
            let mut s = Command::new("sh");
            s.args(["-c", c]);
            try_out(s, Duration::from_secs(1))
        };
        assert_eq!(sh("true"), Ok(()));
        assert_eq!(sh("echo no >&2; false"), Err("no".into()));
        let start = std::time::Instant::now();
        assert_eq!(sh("sleep 60"), Err("no answer in 1 s".into()));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn lines_and_errors() {
        let mut c = Command::new("sh");
        c.args(["-c", "echo one; echo two; echo 'ERROR: no' >&2; exit 3"]);
        let mut got = Vec::new();
        let f = run(c, &Cancel::default(), |l| got.push(l.to_string())).unwrap();
        assert_eq!(got, ["one", "two"]);
        assert!(!f.ok && !f.cancelled);
        assert_eq!(reason(&f.errors), "no");
    }

    #[test]
    fn stops_with_its_children() {
        let mut c = Command::new("sh");
        c.args(["-c", "sleep 30 & sleep 30; echo late"]);
        let cancel = Cancel::default();
        let k = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            k.cancel();
        });
        let t = std::time::Instant::now();
        let f = run(c, &cancel, |_| {}).unwrap();
        assert!(f.cancelled && !f.ok);
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn reasons() {
        assert_eq!(
            reason("x\n[mp4 @ 0x55aa] codec not supported\nConversion failed!\n"),
            "codec not supported"
        );
    }
}
