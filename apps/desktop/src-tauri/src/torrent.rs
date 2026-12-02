//! Magnet links and torrent files: telling a real one from something that only
//! looks like one, and keeping the app's own copy of a torrent file.
//!
//! Nothing here talks to the network. The downloading is aria2's, behind the
//! engine trait.

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use url::Url;

use crate::bencode::{dict_get, string};

/// The largest torrent file accepted. Real ones are rarely over a megabyte.
pub const MAX_TORRENT_FILE: u64 = 10 * 1024 * 1024;

/// The longest magnet link accepted. They carry tracker addresses, so they
/// run far longer than ordinary links.
pub const MAX_MAGNET: usize = 16 * 1024;

/// Whether `text` starts the way a magnet link does, before it is checked.
pub fn looks_like_magnet(text: &str) -> bool {
    text.trim_start()
        .get(..7)
        .is_some_and(|start| start.eq_ignore_ascii_case("magnet:"))
}

/// Whether this is a magnet link that names a torrent: it carries the
/// torrent's hash, as 40 hex or 32 base32 characters.
pub fn is_magnet(url: &Url) -> bool {
    url.scheme() == "magnet"
        && url.as_str().len() <= MAX_MAGNET
        && url.query_pairs().any(|(key, value)| {
            key == "xt"
                && value
                    .get(..9)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("urn:btih:"))
                && is_hash(&value[9..])
        })
}

fn is_hash(text: &str) -> bool {
    match text.len() {
        40 => text.chars().all(|c| c.is_ascii_hexdigit()),
        32 => text
            .chars()
            .all(|c| c.is_ascii_alphabetic() || ('2'..='7').contains(&c)),
        _ => false,
    }
}

/// The name a magnet link gives its torrent, if it gives one. It is only what
/// the list shows until the torrent's own name arrives.
pub fn name_in(url: &Url) -> Option<String> {
    let (_, name) = url.query_pairs().find(|(key, _)| key == "dn")?;
    plain_name(&name)
}

/// A name from outside, reduced to something safe to show in the list.
fn plain_name(name: &str) -> Option<String> {
    let plain: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '/' && *c != '\\')
        .take(200)
        .collect();
    let plain = plain.trim();
    (!plain.is_empty() && !plain.starts_with('.')).then(|| plain.to_owned())
}

/// Whether a link's path ends in `.torrent`, whatever it points at.
pub fn is_torrent_path(url: &Url) -> bool {
    let name = url.path().rsplit('/').next().unwrap_or_default();
    name.len() > 8
        && name
            .get(name.len() - 8..)
            .is_some_and(|end| end.eq_ignore_ascii_case(".torrent"))
}

/// The name inside a torrent file, or nothing if the bytes are not a torrent
/// file: it must describe its pieces and carry a name.
pub fn name_in_file(file: &[u8]) -> Option<String> {
    let info = dict_get(file, b"info")?;
    dict_get(info, b"piece length")?;
    let name = string(dict_get(info, b"name")?)?;
    plain_name(&String::from_utf8_lossy(name))
}

/// Keeps a copy of a torrent file in `dir`, the app's own folder for them, and
/// returns the copy's address. The job is started from the copy, so it can
/// start again after a relaunch even if the user's file has gone.
pub fn store(dir: &Path, file: &[u8]) -> std::io::Result<Url> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    std::fs::create_dir_all(dir)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or(0);
    // Each job gets its own copy, so removing one never takes another's.
    let name = format!(
        "{now:x}-{}-{}.torrent",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    );
    let path = dir.join(name);
    std::fs::write(&path, file)?;
    Url::from_file_path(&path).map_err(|()| std::io::Error::other("the folder has no usable path"))
}

/// Whether `url` is one of the copies [`store`] made in `dir`.
pub fn is_stored(url: &Url, dir: &Path) -> bool {
    url.scheme() == "file"
        && is_torrent_path(url)
        && url
            .to_file_path()
            .is_ok_and(|path| path.parent() == Some(dir) && path.is_file())
}

/// Deletes a stored copy once its job is over. Anything that is not a file
/// address is left alone.
pub fn discard_stored(url: &str) {
    if let Ok(path) = Url::parse(url)
        .map_err(drop)
        .and_then(|url| match url.scheme() {
            "file" => url.to_file_path(),
            _ => Err(()),
        })
    {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "0123456789abcdef0123456789ABCDEF01234567";

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn knows_a_magnet_link_by_its_hash() {
        assert!(is_magnet(&url(&format!("magnet:?xt=urn:btih:{HEX}"))));
        assert!(is_magnet(&url(&format!(
            "magnet:?dn=a&tr=http%3A%2F%2F127.0.0.1%2Fannounce&xt=urn:btih:{HEX}"
        ))));
        assert!(is_magnet(&url(
            "magnet:?xt=urn:btih:ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
        )));
    }

    #[test]
    fn refuses_what_only_starts_like_one() {
        assert!(!is_magnet(&url("magnet:?dn=only-a-name")));
        assert!(!is_magnet(&url("magnet:?xt=urn:btih:abc")));
        assert!(!is_magnet(&url(&format!("magnet:?xt=urn:sha1:{HEX}"))));
        assert!(!is_magnet(&url(&format!(
            "https://example.com/?xt=urn:btih:{HEX}"
        ))));
        let long = format!("magnet:?xt=urn:btih:{HEX}&dn={}", "a".repeat(MAX_MAGNET));
        assert!(!is_magnet(&url(&long)));
    }

    #[test]
    fn spots_the_start_of_a_magnet_link() {
        assert!(looks_like_magnet("  Magnet:?xt=1"));
        assert!(!looks_like_magnet("https://example.com/magnet:"));
        assert!(!looks_like_magnet("mag"));
    }

    fn torrent_file(name: &str) -> Vec<u8> {
        let mut file = b"d8:announce20:http://127.0.0.1/ann4:infod6:lengthi5e4:name".to_vec();
        file.extend_from_slice(format!("{}:{name}", name.len()).as_bytes());
        file.extend_from_slice(b"12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaaee");
        file
    }

    #[test]
    fn reads_the_name_out_of_a_torrent_file_and_nothing_out_of_other_files() {
        assert_eq!(
            name_in_file(&torrent_file("site-photos")).as_deref(),
            Some("site-photos")
        );
        assert_eq!(
            name_in_file(&torrent_file("a/../b")).as_deref(),
            Some("a..b")
        );
        assert_eq!(name_in_file(b"<html>not found</html>"), None);
        assert_eq!(name_in_file(b"d4:infod4:name1:aee"), None);
        assert_eq!(name_in_file(b"d8:announce1:ae"), None);
        let whole = torrent_file("x");
        for cut in 0..whole.len() - 1 {
            assert_eq!(name_in_file(&whole[..cut]), None);
        }
    }

    #[test]
    fn knows_a_torrent_link_by_its_ending() {
        assert!(is_torrent_path(&url(
            "https://example.com/files/A.TORRENT?x=1"
        )));
        assert!(is_torrent_path(&url(
            "file:///Users/me/Downloads/a%20b.torrent"
        )));
        assert!(!is_torrent_path(&url("https://example.com/a.torrent.zip")));
        assert!(!is_torrent_path(&url("https://example.com/.torrent")));
    }

    #[test]
    fn stores_a_copy_per_job_and_knows_its_own_copies() {
        let dir = std::env::temp_dir().join(format!("mbiro-torrents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = store(&dir, b"one").unwrap();
        let second = store(&dir, b"one").unwrap();
        assert_ne!(first, second);
        assert!(is_stored(&first, &dir));
        assert!(!is_stored(&first, &std::env::temp_dir()));
        assert!(!is_stored(&url("file:///etc/hosts"), &dir));

        discard_stored(first.as_str());
        assert!(!is_stored(&first, &dir));
        assert!(is_stored(&second, &dir));
        // Never touches what is not a file address.
        discard_stored("magnet:?xt=urn:btih:abc");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn takes_a_plain_name_from_the_link() {
        let named = url(&format!("magnet:?xt=urn:btih:{HEX}&dn=Site+photos%2F2024"));
        assert_eq!(name_in(&named).as_deref(), Some("Site photos2024"));
        assert_eq!(name_in(&url(&format!("magnet:?xt=urn:btih:{HEX}"))), None);
        assert_eq!(name_in(&url("magnet:?dn=.hidden")), None);
    }
}
