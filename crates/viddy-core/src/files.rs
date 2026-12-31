//! Files where they lie: on disk, or on a network share that is read
//! without being mounted.
//!
//! On a desktop a share is a folder like any other once it is mounted (see
//! [`crate::smb`]). Android has no way to mount one, so there the app hands
//! in what reads them ([`set_shares`]), and paths written as
//! `smb://server/share/folder/file` are used as they are. These functions
//! stand in for those of `std::fs` wherever a path may be such a one; the
//! player and FFmpeg get an address of this device instead ([`url`]).

use crate::smb::is_url;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Meta {
    pub dir: bool,
    pub len: u64,
    /// A link: when it is a folder, it may lead back up.
    pub link: bool,
}

/// What reads network shares, by `smb://` paths. Its errors are for people;
/// `PermissionDenied` means that signing in may help.
pub trait Shares: Send + Sync {
    fn metadata(&self, path: &Path) -> io::Result<Meta>;
    fn list(&self, folder: &Path) -> io::Result<Vec<(String, Meta)>>;
    /// `len` bytes from `at` on (fewer at the file's end).
    fn read(&self, path: &Path, at: u64, len: usize) -> io::Result<Vec<u8>>;
    /// The address a player on this device finds a file at.
    fn url(&self, path: &Path) -> Option<String>;
}

static SHARES: OnceLock<Box<dyn Shares>> = OnceLock::new();

/// Has `smb://` paths read by `shares` from now on, not mounted. Only the
/// first call counts.
pub fn set_shares(shares: Box<dyn Shares>) {
    let _ = SHARES.set(shares);
}

fn shares_for(p: &Path) -> Option<&'static dyn Shares> {
    is_url(p).then(|| SHARES.get()).flatten().map(|s| &**s)
}

/// Whether a path is on a share that is read without being mounted: what
/// is done with it can wait for the network.
pub fn on_share(p: &Path) -> bool {
    shares_for(p).is_some()
}

/// What the player and FFmpeg open a file by.
pub fn url(p: &Path) -> String {
    shares_for(p)
        .and_then(|s| s.url(p))
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// (Follows links on disk, but says that it was one.)
pub fn metadata(p: &Path) -> io::Result<Meta> {
    if let Some(s) = shares_for(p) {
        return s.metadata(p);
    }
    let m = std::fs::metadata(p)?;
    Ok(Meta {
        dir: m.is_dir(),
        len: m.len(),
        link: p.is_symlink(),
    })
}

pub fn is_file(p: &Path) -> bool {
    metadata(p).is_ok_and(|m| !m.dir)
}
pub fn is_dir(p: &Path) -> bool {
    metadata(p).is_ok_and(|m| m.dir)
}

/// What is in a folder; what can't be looked at (a link that leads nowhere)
/// is left out.
pub fn list(dir: &Path) -> io::Result<Vec<(PathBuf, Meta)>> {
    if let Some(s) = shares_for(dir) {
        let items = s.list(dir)?.into_iter();
        return Ok(items.map(|(n, m)| (dir.join(n), m)).collect());
    }
    let items = std::fs::read_dir(dir)?.flatten().map(|e| e.path());
    Ok(items
        .filter_map(|p| metadata(&p).ok().map(|m| (p, m)))
        .collect())
}

/// The whole of a (small) file.
pub fn read(p: &Path) -> io::Result<Vec<u8>> {
    match shares_for(p) {
        Some(s) => s.read(p, 0, s.metadata(p)?.len as usize),
        None => std::fs::read(p),
    }
}

/// A piece of a file on a share, whole or not at all.
pub(crate) fn read_piece(p: &Path, at: u64, len: usize) -> Option<Vec<u8>> {
    let b = shares_for(p)?.read(p, at, len).ok()?;
    (b.len() == len).then_some(b)
}

/// The folder a path is in; none for a disk's top, and for a server.
pub fn parent(p: &Path) -> Option<&Path> {
    let up = p.parent()?;
    // ("smb://server" is in nothing: "smb:" is no place.)
    (!is_url(p) || up.components().count() > 1).then_some(up)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_the_top() {
        let up = |p: &'static str| parent(Path::new(p)).map(Path::to_path_buf);
        assert_eq!(up("smb://nas/films/New"), Some("smb://nas/films".into()));
        assert_eq!(up("smb://nas/films"), Some("smb://nas".into()));
        assert_eq!(up("smb://nas"), None);
        assert_eq!(up("/films"), Some("/".into()));
        assert_eq!(up("/"), None);
    }
}
