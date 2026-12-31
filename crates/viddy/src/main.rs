//! Viddy on the desktop: the command line, then the window.

fn main() -> anyhow::Result<()> {
    // (Before there are other threads.)
    viddy_player::prepare();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut opts = viddy::StartOptions::default();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--fullscreen") => opts.fullscreen = Some(true),
            Some("--windowed") => opts.fullscreen = Some(false),
            Some("--close-at-end") => opts.close_at_end = true,
            Some("--version") => {
                println!("viddy {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--help" | "-h") => {
                println!(
                    "Usage: viddy [OPTIONS] [FILE, FOLDER or ADDRESS]\n\n\
                     A FILE plays at once, as does a disc (its drive, image or folder); any other\n\
                     FOLDER opens in the file browser; an ADDRESS (a web page with a video, a\n\
                     stream) is looked up, to stream or save it.\n\n\
                     Options:\n  --fullscreen, --windowed\n  \
                     --close-at-end  close when the video has played to its end (this time)\n  \
                     --version, --help\n\n\
                     Environment:\n  VIDDY_HOME      keep settings below this folder\n  \
                     VIDDY_BUNDLE    the folder with Viddy's lib/ and bin/"
                );
                return Ok(());
            }
            _ => opts.open = Some(arg.into()),
        }
    }
    viddy::run(opts)
}
