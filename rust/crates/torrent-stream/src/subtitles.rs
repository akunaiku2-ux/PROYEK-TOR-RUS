//! Bundled subtitle discovery for a video inside the same torrent (BAB 10.5).

/// Subtitle extensions recognised in a torrent.
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub"];

/// A subtitle file found next to a video, with its language if the name shows one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleFile {
    pub path: String,
    /// ISO 639-1 code (`id`, `en`, `ja`) when the file name carries a known tag.
    pub language: Option<&'static str>,
}

/// Whether a path has a subtitle extension (case-insensitive).
pub fn is_subtitle(path: &str) -> bool {
    extension(path).is_some_and(|ext| SUBTITLE_EXTENSIONS.contains(&ext.as_str()))
}

/// Language from the tags of a file name, e.g. `Movie.en.srt` -> `en`, `Film.ind.ass` -> `id`.
pub fn language_tag(path: &str) -> Option<&'static str> {
    let name = base_name(path).to_ascii_lowercase();
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .find_map(|token| match token {
            "id" | "ind" => Some("id"),
            "en" | "eng" => Some("en"),
            "ja" | "jpn" => Some("ja"),
            _ => None,
        })
}

/// Find subtitles for `video_path` among `candidates` (`(path, selected)` pairs).
///
/// Files that are not selected (`Skip`) are left out unless the user asked for them. Files whose
/// stem starts with the video stem come first, then shallower paths, then names in order.
pub fn discover(video_path: &str, candidates: &[(String, bool)]) -> Vec<SubtitleFile> {
    let video_stem = stem(base_name(video_path)).to_ascii_lowercase();
    let mut scored: Vec<(u8, usize, String)> = candidates
        .iter()
        .filter(|(path, selected)| *selected && is_subtitle(path))
        .map(|(path, _)| {
            let file_stem = stem(base_name(path)).to_ascii_lowercase();
            let prefix_rank = if !video_stem.is_empty() && file_stem.starts_with(&video_stem) {
                0
            } else {
                1
            };
            let depth = path.matches('/').count();
            (prefix_rank, depth, path.clone())
        })
        .collect();
    scored.sort();
    scored
        .into_iter()
        .map(|(_, _, path)| SubtitleFile {
            language: language_tag(&path),
            path,
        })
        .collect()
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn extension(path: &str) -> Option<String> {
    base_name(path)
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(path: &str, selected: bool) -> (String, bool) {
        (path.to_owned(), selected)
    }

    #[test]
    fn detects_subtitle_extensions_case_insensitively() {
        assert!(is_subtitle("Subs/Indonesian.SRT"));
        assert!(is_subtitle("a.vtt"));
        assert!(!is_subtitle("movie.mkv"));
        assert!(!is_subtitle("noext"));
    }

    #[test]
    fn language_tags_map_to_iso_codes() {
        assert_eq!(language_tag("Movie.2026.id.srt"), Some("id"));
        assert_eq!(language_tag("Film.ind.ass"), Some("id"));
        assert_eq!(language_tag("Movie.eng.srt"), Some("en"));
        assert_eq!(language_tag("Anime/Show.jpn.vtt"), Some("ja"));
        assert_eq!(language_tag("Movie.srt"), None);
    }

    #[test]
    fn prefix_matches_come_first_and_skip_files_are_dropped() {
        let video = "Movie.2026.mkv";
        let found = discover(
            video,
            &[
                cand("Subs/Indonesian.srt", true),
                cand("Movie.2026.en.srt", true),
                cand("Movie.2026.id.srt", true),
                cand("Movie.2026.fr.srt", false),
                cand("Movie.2026.nfo", true),
            ],
        );
        let paths: Vec<&str> = found.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "Movie.2026.en.srt",
                "Movie.2026.id.srt",
                "Subs/Indonesian.srt"
            ]
        );
        assert_eq!(found[1].language, Some("id"));
        // "Indonesian" is not a recognised tag, so the language stays unknown.
        assert_eq!(found[2].language, None);
    }
}
