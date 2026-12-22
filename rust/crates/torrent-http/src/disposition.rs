//! File name selection (BAB 9.2): `Content-Disposition` first, then the URL, then an id.

use percent_encoding::percent_decode_str;

/// Longest file name kept, in UTF-8 bytes.
pub const MAX_NAME_BYTES: usize = 240;

/// Pick a safe file name. `url_path` is the URL path (no scheme or host), `id` is a short id
/// used only when nothing else gives a usable name.
pub fn choose_file_name(content_disposition: Option<&str>, url_path: &str, id: &str) -> String {
    content_disposition
        .and_then(parse_content_disposition)
        .and_then(|raw| sanitize_basename(&raw))
        .or_else(|| last_path_segment(url_path).and_then(|raw| sanitize_basename(&raw)))
        .unwrap_or_else(|| format!("download_{id}"))
}

/// `filename*` (RFC 5987, UTF-8) wins over `filename`.
fn parse_content_disposition(value: &str) -> Option<String> {
    let mut extended = None;
    let mut plain = None;
    for param in value.split(';').map(str::trim) {
        let Some((name, raw)) = param.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.eq_ignore_ascii_case("filename*") {
            extended = decode_extended(raw.trim());
        } else if name.eq_ignore_ascii_case("filename") {
            plain = Some(unquote(raw.trim()).to_owned());
        }
    }
    extended.or(plain)
}

/// Decode `charset'language'percent-encoded-value`. Only UTF-8 is accepted.
fn decode_extended(value: &str) -> Option<String> {
    let (charset, rest) = value.split_once('\'')?;
    let (_language, encoded) = rest.split_once('\'')?;
    if !charset.eq_ignore_ascii_case("utf-8") {
        return None;
    }
    percent_decode_str(encoded)
        .decode_utf8()
        .ok()
        .map(|s| s.into_owned())
}

fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value)
}

fn last_path_segment(url_path: &str) -> Option<String> {
    let path = url_path.split('?').next().unwrap_or("");
    let segment = path.rsplit('/').find(|s| !s.is_empty())?;
    percent_decode_str(segment)
        .decode_utf8()
        .ok()
        .map(|s| s.into_owned())
}

/// Reduce a name to one safe base name, or `None` if nothing usable is left.
///
/// Removes directory parts, control characters and characters Windows forbids, drops trailing
/// dots and spaces, rejects `.` and `..`, prefixes Windows reserved names with `_`, and caps the
/// length at [`MAX_NAME_BYTES`] bytes.
pub fn sanitize_basename(raw: &str) -> Option<String> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).to_owned();
    if trimmed.is_empty() {
        return None;
    }
    let name = if is_reserved_windows(&trimmed) {
        format!("_{trimmed}")
    } else {
        trimmed
    };
    Some(truncate_utf8(&name, MAX_NAME_BYTES))
}

fn is_reserved_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
}

fn truncate_utf8(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if i + c.len_utf8() > max {
            break;
        }
        end = i + c.len_utf8();
    }
    s[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc5987_name_wins_over_plain_name() {
        let cd = r#"attachment; filename="plain.bin"; filename*=UTF-8''movie%20%231.mkv"#;
        assert_eq!(choose_file_name(Some(cd), "/x", "id"), "movie #1.mkv");
    }

    #[test]
    fn quoted_plain_name_is_used_when_no_extended_name() {
        assert_eq!(
            choose_file_name(Some("attachment; filename=\"a b.iso\""), "/x", "id"),
            "a b.iso"
        );
    }

    #[test]
    fn traversal_is_stripped_to_a_base_name() {
        assert_eq!(
            sanitize_basename("../../etc/passwd").as_deref(),
            Some("passwd")
        );
        assert_eq!(
            sanitize_basename("..\\..\\boot.ini").as_deref(),
            Some("boot.ini")
        );
        assert_eq!(sanitize_basename("..").as_deref(), None);
        assert_eq!(sanitize_basename("a\0b").as_deref(), Some("ab"));
    }

    #[test]
    fn windows_reserved_names_are_prefixed() {
        assert_eq!(sanitize_basename("CON.txt").as_deref(), Some("_CON.txt"));
        assert_eq!(sanitize_basename("lpt1").as_deref(), Some("_lpt1"));
        assert_eq!(sanitize_basename("COM0.bin").as_deref(), Some("COM0.bin"));
    }

    #[test]
    fn trailing_dots_and_forbidden_characters_are_removed() {
        assert_eq!(
            sanitize_basename("name?.mp4. ").as_deref(),
            Some("name.mp4")
        );
    }

    #[test]
    fn long_names_are_capped_on_char_boundaries() {
        let long = "é".repeat(200); // 400 bytes
        let name = sanitize_basename(&long).unwrap();
        assert!(name.len() <= MAX_NAME_BYTES);
        assert!(name.chars().all(|c| c == 'é'));
    }

    #[test]
    fn falls_back_to_url_then_id() {
        assert_eq!(
            choose_file_name(None, "/files/Report%202026.pdf?x=1", "id"),
            "Report 2026.pdf"
        );
        assert_eq!(choose_file_name(None, "/", "abc12345"), "download_abc12345");
    }
}
