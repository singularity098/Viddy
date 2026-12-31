//! Network shares, for Viddy to read by `smb://` paths: what
//! `viddy_core::files` asks for, answered by the `smb-shares` crate.

use smb_shares::{Address, Item, Login, Seal, Server, Shares};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use viddy_core::files::{self, Meta};

/// Encrypts the shares' logins with a key of the system's (the Android
/// Keystore's), which never leaves it. Null when it can't.
#[uniffi::export(callback_interface)]
pub trait Vault: Send + Sync {
    fn seal(&self, open: Vec<u8>) -> Option<Vec<u8>>;
    fn open(&self, sealed: Vec<u8>) -> Option<Vec<u8>>;
}

struct Sealed(Box<dyn Vault>);

impl Seal for Sealed {
    fn seal(&self, open: &[u8]) -> Option<Vec<u8>> {
        self.0.seal(open.to_vec())
    }
    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        self.0.open(sealed.to_vec())
    }
}

static SHARES: OnceLock<Shares> = OnceLock::new();

/// From here on shares can be read. `config`: the settings' folder, inside
/// the app's private one, which the logins are kept in.
pub fn start(config: &Path, vault: Box<dyn Vault>) {
    let started = Shares::new(config.join("shares.sealed"), Box::new(Sealed(vault)))
        .and_then(|s| Server::start(s.clone()).map(|server| (s, server)));
    match started {
        Ok((shares, server)) => {
            if SHARES.set(shares.clone()).is_ok() {
                files::set_shares(Box::new(Reader { shares, server }));
            }
        }
        Err(e) => log::error!("network shares can't be read: {e}"),
    }
}

struct Reader {
    shares: Shares,
    /// What the player reads them through.
    server: Server,
}

fn meta(i: &Item) -> Meta {
    Meta {
        dir: i.dir,
        len: i.size,
        link: i.link,
    }
}

impl files::Shares for Reader {
    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        self.shares.stat(path).map(|i| meta(&i))
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<(String, Meta)>> {
        let items = self.shares.list(folder)?;
        Ok(items.iter().map(|i| (i.name.clone(), meta(i))).collect())
    }
    fn read(&self, path: &Path, at: u64, len: usize) -> io::Result<Vec<u8>> {
        let f = self.shares.open(path)?;
        let mut out = vec![0; len.min(f.len().saturating_sub(at) as usize)];
        let mut n = 0;
        while n < out.len() {
            match f.read_at(at + n as u64, &mut out[n..])? {
                0 => break,
                more => n += more,
            }
        }
        out.truncate(n);
        Ok(out)
    }
    fn url(&self, path: &Path) -> Option<String> {
        self.server.url(path)
    }
}

/// Has a folder read anew the next time.
pub fn refresh(folder: &Path) {
    if let Some(s) = SHARES.get() {
        s.refresh(folder);
    }
}

/// The servers signed in to, and as whom.
pub fn signed_in() -> Vec<(String, String)> {
    SHARES.get().map(Shares::signed_in).unwrap_or_default()
}

/// Whose login is used for the server `path` is on ("" for none).
pub fn user_of(path: &Path) -> String {
    Address::of(path)
        .and_then(|a| SHARES.get()?.user(&a.server))
        .unwrap_or_default()
}

/// Signs in where `address` says (as someone types it), and keeps the login
/// if it works. Gives back the folder's path, and whether the login could
/// be kept for the next start.
pub fn sign_in(address: &str, user: &str, password: &str) -> Result<(PathBuf, bool), String> {
    let (address, in_address) = Address::typed(address)
        .ok_or("Give the server and the share, as in nas/films or smb://nas/films")?;
    let shares = SHARES.get().ok_or("Network shares can't be read")?;
    let user = Some(user.trim())
        .filter(|u| !u.is_empty())
        .unwrap_or(&in_address);
    let path = address.to_path();
    shares.refresh(&path);
    let kept = shares
        .sign_in(&address, Login::new(user, password))
        .and_then(|kept| shares.list(&path).map(|_| kept))
        .map_err(|e| sentence(&e.to_string()))?;
    Ok((path, kept))
}

pub fn sign_out(server: &str) {
    if let Some(s) = SHARES.get() {
        s.sign_out(server);
    }
}

/// An error as it stands on its own.
pub fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        // (A server's name, or its address, stays as it is.)
        Some(f) if s.starts_with("this ") || s.starts_with("no ") => {
            f.to_uppercase().chain(c).collect()
        }
        _ => s.to_string(),
    }
}
