//! Just enough bencoding (the format of torrent files and DHT messages) to
//! pick values out of data that may be hostile: every step is bounds-checked,
//! and nesting is limited. Nothing here builds or changes such data.

/// The value stored under `key` in the dictionary that `data` starts with.
pub(crate) fn dict_get<'a>(data: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let mut rest = data.strip_prefix(b"d")?;
    while !rest.starts_with(b"e") {
        let (name, after_name) = split_string(rest)?;
        let value_length = value_length(after_name, 0)?;
        if name == key {
            return Some(&after_name[..value_length]);
        }
        rest = &after_name[value_length..];
    }
    None
}

/// The bytes of a bencoded string.
pub(crate) fn string(data: &[u8]) -> Option<&[u8]> {
    split_string(data).map(|(text, _)| text)
}

/// A bencoded string at the start of `data`, and what follows it.
fn split_string(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = data.iter().take(8).position(|byte| *byte == b':')?;
    let length: usize = std::str::from_utf8(&data[..colon]).ok()?.parse().ok()?;
    let rest = &data[colon + 1..];
    (length <= rest.len()).then(|| rest.split_at(length))
}

/// How many bytes the bencoded value at the start of `data` takes up.
fn value_length(data: &[u8], depth: u8) -> Option<usize> {
    if depth > 8 {
        return None;
    }
    match data.first()? {
        b'i' => data
            .iter()
            .position(|byte| *byte == b'e')
            .map(|end| end + 1),
        b'l' | b'd' => {
            let mut at = 1;
            while *data.get(at)? != b'e' {
                at += value_length(&data[at..], depth + 1)?;
            }
            Some(at + 1)
        }
        _ => {
            let (text, _) = split_string(data)?;
            let digits = data.iter().position(|byte| *byte == b':')?;
            Some(digits + 1 + text.len())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_values_by_key_and_steps_over_the_rest() {
        let data = b"d1:ai7e1:bl1:x1:ye1:cd1:k3:vale1:d4:teste";
        assert_eq!(dict_get(data, b"a"), Some(&b"i7e"[..]));
        assert_eq!(
            dict_get(data, b"c")
                .and_then(|c| dict_get(c, b"k"))
                .and_then(string),
            Some(&b"val"[..])
        );
        assert_eq!(dict_get(data, b"d").and_then(string), Some(&b"test"[..]));
        assert_eq!(dict_get(data, b"zz"), None);
    }

    #[test]
    fn makes_nothing_of_broken_data() {
        let whole = b"d1:ad1:bl1:xee1:c3:abce";
        for cut in 0..whole.len() {
            // No panic, whatever arrives.
            let _ = dict_get(&whole[..cut], b"c");
        }
        assert_eq!(dict_get(b"d1:a999:xe", b"a"), None);
        assert_eq!(dict_get(b"l1:ae", b"a"), None);
        assert_eq!(dict_get(&[b'd'; 64], b"a"), None);
        assert_eq!(string(b"5:ab"), None);
    }
}
