//! What the fuzz targets call (`fuzz/`): addresses as typed or handed over,
//! and what a player asks of the server on this device.

/// Any bytes at all must neither panic nor take long.
pub fn addresses(data: &[u8]) {
    let all = String::from_utf8_lossy(data);
    if let Some((a, _)) = crate::Address::typed(&all) {
        let path = a.to_path();
        let _ = (a.split(), a.socket(), crate::parent(&path));
        assert!(crate::is_share(&path), "{path:?}");
    }
    let _ = crate::parent(std::path::Path::new(all.as_ref()));
    #[cfg(feature = "serve")]
    crate::serve::fuzz(&all, data.len() as u64);
}
