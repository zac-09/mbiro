//! Magnet links: telling a real one from something that only starts like one.
//!
//! Nothing here talks to the network. The downloading is aria2's, behind the
//! engine trait.

use url::Url;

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
    let plain: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '/' && *c != '\\')
        .take(200)
        .collect();
    let plain = plain.trim();
    (!plain.is_empty() && !plain.starts_with('.')).then(|| plain.to_owned())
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

    #[test]
    fn takes_a_plain_name_from_the_link() {
        let named = url(&format!("magnet:?xt=urn:btih:{HEX}&dn=Site+photos%2F2024"));
        assert_eq!(name_in(&named).as_deref(), Some("Site photos2024"));
        assert_eq!(name_in(&url(&format!("magnet:?xt=urn:btih:{HEX}"))), None);
        assert_eq!(name_in(&url("magnet:?dn=.hidden")), None);
    }
}
