//! Filter untrusted video extractor metadata before exposing format choices.

use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoFormat {
    pub id: String,
    pub extension: String,
    pub height: Option<u32>,
    pub has_audio: bool,
    pub audio_only: bool,
    pub kbps: Option<u32>,
    pub fps: Option<u16>,
    pub hdr: bool,
    pub direct: bool,
    pub codec: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoMetadata {
    pub title: String,
    pub formats: Vec<VideoFormat>,
    pub audio_formats: Vec<String>,
    pub fast_youtube: bool,
}

/// Accept a single HTTP(S) page URL without embedded credentials.
pub fn validate_page_url(input: &str) -> Result<(), &'static str> {
    let parsed = url::Url::parse(input).map_err(|_| "URL video tidak valid")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("URL video harus berupa HTTP(S) tanpa kredensial");
    }
    Ok(())
}

pub(crate) fn safe_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

// ':' cannot occur in an extractor ID accepted by safe_id.
pub const MP3: &str = ":mp3";

impl VideoMetadata {
    pub fn mp3_source(&self) -> Option<&VideoFormat> {
        self.formats.iter().find(|f| f.audio_only)
            .or_else(|| self.formats.iter().rev().find(|f| f.has_audio))
    }
}

/// A selector constructed exclusively from a format offered by the probe.
/// Separate audio requires ffmpeg and an available audio-only format.
pub fn select_format(
    metadata: &VideoMetadata,
    id: &str,
    ffmpeg_available: bool,
) -> Result<String, &'static str> {
    let id = if id == MP3 {
        if !ffmpeg_available { return Err("Konversi MP3 memerlukan ffmpeg"); }
        metadata.mp3_source().ok_or("Audio tidak tersedia")?.id.as_str()
    } else { id };
    if !safe_id(id) {
        return Err("Pilihan format tidak valid");
    }
    let format = metadata
        .formats
        .iter()
        .find(|format| format.id == id)
        .ok_or("Format tidak lagi tersedia. Periksa video lagi")?;
    if format.audio_only {
        return Ok(format!("bestaudio[format_id={id}]"));
    }
    if format.has_audio {
        return Ok(format!("best*[format_id={id}]"));
    }
    if !ffmpeg_available {
        return Err("Penggabungan video dan audio memerlukan komponen ffmpeg");
    }
    let audio = metadata
        .audio_formats
        .first()
        .filter(|audio| safe_id(audio))
        .ok_or("Audio untuk kualitas ini tidak tersedia")?;
    Ok(format!("best*[format_id={id}]+best*[format_id={audio}]"))
}

pub(crate) const AUDIO_EXTENSIONS: &[&str] = &["m4a", "webm", "opus", "ogg", "mp3", "aac", "flac", "wav", "mp4"];
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "webm", "mkv", "mov", "flv", "m4v", "avi", "ts"];

pub fn youtube_page(id: &str) -> Result<String, &'static str> {
    if id.len() != 11 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
        return Err("ID video YouTube tidak valid.");
    }
    Ok(format!("https://www.youtube.com/watch?v={id}"))
}

pub fn valid_output_extension(ext: &str) -> bool {
    AUDIO_EXTENSIONS.contains(&ext) || VIDEO_EXTENSIONS.contains(&ext)
}

fn codec_present(format: &Value, field: &str) -> bool {
    format
        .get(field)
        .and_then(Value::as_str)
        .is_some_and(|v| !v.is_empty() && v != "none")
}

fn marked_drm(value: &Value) -> bool {
    value
        .get("has_drm")
        .is_some_and(|flag| !flag.is_null() && flag != &Value::Bool(false))
}

/// Parse only display and selection data; never retain extractor URLs or headers.
pub fn parse_metadata(input: &[u8]) -> Result<VideoMetadata, &'static str> {
    if input.len() > 8 * 1024 * 1024 {
        return Err("Metadata video terlalu besar");
    }
    let root: Value = serde_json::from_slice(input).map_err(|_| "Metadata video tidak valid")?;
    if marked_drm(&root) {
        return Err("Video bertanda DRM belum didukung");
    }
    if root
        .get("_type")
        .and_then(Value::as_str)
        .is_some_and(|t| t == "playlist" || t == "multi_video")
    {
        return Err("Playlist belum didukung; pilih satu video");
    }
    let title = root
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Video")
        .chars()
        .filter(|c| !c.is_control())
        .take(240)
        .collect::<String>();
    let entries = root
        .get("formats")
        .and_then(Value::as_array)
        .ok_or("Format video tidak tersedia")?;
    // A selector matches by ID, so even an unusable or DRM-marked duplicate
    // makes that ID ambiguous. Do not offer it for either video or audio.
    let mut id_counts = HashMap::new();
    for entry in entries {
        if let Some(id) = entry
            .get("format_id")
            .and_then(Value::as_str)
            .filter(|id| safe_id(id))
        {
            *id_counts.entry(id).or_insert(0usize) += 1;
        }
    }
    let mut formats = Vec::new();
    let mut audio_formats = Vec::new();
    let mut direct_audio = None;
    for entry in entries.iter().take(10_000) {
        if marked_drm(entry) {
            continue;
        }
        let Some(id) = entry
            .get("format_id")
            .and_then(Value::as_str)
            .filter(|id| safe_id(id))
        else {
            continue;
        };
        if id_counts.get(id) != Some(&1) {
            continue;
        }
        let audio = codec_present(entry, "acodec");
        let video = codec_present(entry, "vcodec");
        let audio_only = audio && entry["vcodec"] == "none";
        if audio_only {
            audio_formats.push(id.to_owned());
        }
        if !video && !audio_only {
            continue;
        }
        let extension = entry
            .get("ext")
            .and_then(Value::as_str)
            .filter(|v| v.len() <= 12 && v.bytes().all(|b| b.is_ascii_alphanumeric()))
            .unwrap_or("unknown")
            .to_string();
        if audio_only && !AUDIO_EXTENSIONS.contains(&extension.as_str()) {
            continue;
        }
        // Prefer a direct audio stream over a segmented playlist when merging.
        if audio_only && entry["protocol"] == "https" {
            let rank = (extension == "m4a", !id.ends_with("-drc"), entry["abr"].as_f64().unwrap_or_default() as u32);
            if direct_audio.is_none_or(|(best, _)| rank > best) {
                direct_audio = Some((rank, audio_formats.len() - 1));
            }
        }
        let height = entry
            .get("height")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0 && *n <= 32_768);
        formats.push(VideoFormat {
            id: id.to_string(),
            extension,
            height,
            has_audio: audio,
            audio_only,
            fps: entry["fps"].as_f64().filter(|n| (1.0..=480.0).contains(n)).map(|n| n.round() as u16),
            hdr: entry["dynamic_range"].as_str().is_some_and(|s| s.starts_with("HDR") || matches!(s, "HLG" | "DV")),
            direct: entry["protocol"] == "https",
            codec: match entry["vcodec"].as_str().unwrap_or_default() {
                s if s.starts_with("avc") || s == "h264" => "H.264",
                s if s.starts_with("vp9") || s.starts_with("vp09") => "VP9",
                s if s.starts_with("av01") => "AV1",
                _ => "",
            },
            kbps: (if audio_only { entry["abr"].as_f64() } else { entry["vbr"].as_f64() }).or_else(|| entry["tbr"].as_f64())
                .filter(|n| (1.0..=100_000.0).contains(n)).map(|n| n.round() as u32),
        });
    }
    if formats.is_empty() {
        return Err("Format video atau audio tanpa DRM tidak tersedia");
    }
    formats.sort_by(|a, b| b.audio_only.cmp(&a.audio_only).then_with(|| {
        if a.audio_only { b.kbps.cmp(&a.kbps) } else { b.height.cmp(&a.height) }
    }).then_with(|| a.id.cmp(&b.id)));
    if let Some((_, index)) = direct_audio {
        audio_formats.swap(0, index);
    }
    Ok(VideoMetadata {
        title,
        formats,
        audio_formats,
        fast_youtube: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_prefers_direct_audio_over_first_playlist() {
        let data = parse_metadata(br#"{"formats":[
            {"format_id":"233","vcodec":"none","acodec":"aac","ext":"mp4","protocol":"m3u8_native"},
            {"format_id":"140","vcodec":"none","acodec":"aac","ext":"m4a","protocol":"https"},
            {"format_id":"136","vcodec":"avc","acodec":"none"}
        ]}"#).unwrap();
        assert_eq!(select_format(&data, "136", true).unwrap(), "best*[format_id=136]+best*[format_id=140]");
    }

    #[test]
    fn audio_only_selects_one_stream_without_merging() {
        let data = parse_metadata(br#"{"formats":[
            {"format_id":"140","vcodec":"none","acodec":"aac","ext":"m4a","abr":129.5},
            {"format_id":"bad","vcodec":"none","acodec":"aac","ext":"exe"},
            {"format_id":"drm","vcodec":"none","acodec":"aac","ext":"m4a","has_drm":true}
        ]}"#).unwrap();
        assert_eq!(data.formats.len(), 1);
        assert_eq!(data.formats[0].kbps, Some(130));
        assert_eq!(select_format(&data, "140", false).unwrap(), "bestaudio[format_id=140]");
        assert_eq!(select_format(&data, MP3, true).unwrap(), "bestaudio[format_id=140]");
        assert!(select_format(&data, MP3, false).is_err());
    }

    #[test]
    fn metadata_filters_drm_and_never_exposes_urls_or_headers() {
        let data = br#"{"title":"A\nB","formats":[
          {"format_id":"v1080","ext":"mp4","height":1080,"vcodec":"avc1","acodec":"none","url":"https://example.invalid/?secret=private","http_headers":{"Cookie":"secret"}},
          {"format_id":"a1","vcodec":"none","acodec":"aac"},
          {"format_id":"drm","vcodec":"avc1","acodec":"aac","has_drm":true},
          {"format_id":"bad+selector","vcodec":"avc1","acodec":"aac"},
          {"format_id":"maybe-drm","vcodec":"avc1","acodec":"aac","has_drm":"maybe"},
          {"format_id":"v720","ext":"webm","height":720,"vcodec":"vp9","acodec":"opus"}
        ]}"#;
        let result = parse_metadata(data).unwrap();
        assert_eq!(result.title, "AB");
        assert_eq!(result.formats.len(), 2);
        assert_eq!(result.formats[0].id, "v1080");
        assert!(!result.formats[0].has_audio);
        assert!(result.formats[1].has_audio);
        assert_eq!(result.audio_formats, vec!["a1"]);
        assert!(!format!("{result:?}").contains("secret"));
    }

    #[test]
    fn rejects_playlists_invalid_formats_and_large_metadata() {
        assert!(parse_metadata(br#"{"_type":"playlist","formats":[]}"#).is_err());
        assert!(parse_metadata(
            br#"{"formats":[{"format_id":"x","vcodec":"avc","has_drm":true}]}"#
        )
        .is_err());
        assert!(parse_metadata(&vec![b' '; 8 * 1024 * 1024 + 1]).is_err());
        assert!(parse_metadata(b"not json").is_err());
    }

    #[test]
    fn rejects_video_level_drm_even_when_format_is_unmarked() {
        for marker in ["true", "\"maybe\""] {
            let input = format!(
                r#"{{"has_drm":{marker},"formats":[{{"format_id":"v","vcodec":"avc","acodec":"aac"}}]}}"#
            );
            assert!(parse_metadata(input.as_bytes())
                .unwrap_err()
                .contains("DRM"));
        }
        let input =
            br#"{"has_drm":false,"formats":[{"format_id":"v","vcodec":"avc","acodec":"aac"}]}"#;
        assert!(parse_metadata(input).is_ok());
    }

    #[test]
    fn excludes_duplicate_format_ids_even_when_other_entry_has_drm() {
        let input = br#"{"formats":[
            {"format_id":"ambiguous","vcodec":"avc","acodec":"aac"},
            {"format_id":"ambiguous","vcodec":"avc","acodec":"aac","has_drm":true},
            {"format_id":"audio","vcodec":"none","acodec":"aac"},
            {"format_id":"audio","vcodec":"none","acodec":"aac"},
            {"format_id":"video","vcodec":"avc","acodec":"none"}
        ]}"#;
        let metadata = parse_metadata(input).unwrap();
        assert_eq!(metadata.formats.len(), 1);
        assert_eq!(metadata.formats[0].id, "video");
        assert!(metadata.audio_formats.is_empty());
        assert!(select_format(&metadata, "ambiguous", true).is_err());
        assert!(select_format(&metadata, "video", true).is_err());
    }

    #[test]
    fn duplicate_beyond_display_limit_still_makes_id_ambiguous() {
        let mut entries = vec![serde_json::json!({
            "format_id": "duplicate", "vcodec": "avc", "acodec": "aac"
        })];
        entries.extend((0..9_999).map(|_| serde_json::json!({})));
        entries.push(serde_json::json!({
            "format_id": "duplicate", "has_drm": true
        }));
        let data = serde_json::to_vec(&serde_json::json!({"formats": entries})).unwrap();
        assert!(parse_metadata(&data).is_err());
    }

    #[test]
    fn page_url_rejects_other_schemes_and_credentials() {
        assert!(validate_page_url("https://example.invalid/watch?v=1").is_ok());
        for url in [
            "file:///secret",
            "https://user:pass@example.invalid/",
            "--help",
            "javascript:alert(1)",
        ] {
            assert!(validate_page_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn selector_only_uses_offered_formats_and_requires_audio_and_ffmpeg() {
        let mut metadata = parse_metadata(
            br#"{"formats":[
            {"format_id":"1080","vcodec":"h264","acodec":"none"},
            {"format_id":"720","vcodec":"h264","acodec":"aac"},
            {"format_id":"audio","vcodec":"none","acodec":"aac"}
        ]}"#,
        )
        .unwrap();
        assert_eq!(
            select_format(&metadata, "720", false).unwrap(),
            "best*[format_id=720]"
        );
        assert_eq!(
            select_format(&metadata, "1080", true).unwrap(),
            "best*[format_id=1080]+best*[format_id=audio]"
        );
        assert!(select_format(&metadata, "1080", false).is_err());
        assert!(select_format(&metadata, "720+bestaudio", true).is_err());
        assert!(select_format(&metadata, "unoffered", true).is_err());
        metadata.audio_formats.clear();
        assert!(select_format(&metadata, "1080", true).is_err());
    }

    #[test]
    fn selector_treats_special_names_and_extensions_as_exact_ids() {
        let metadata = parse_metadata(
            br#"{"formats":[
            {"format_id":"best","vcodec":"avc","acodec":"none"},
            {"format_id":"mp4","vcodec":"avc","acodec":"aac"},
            {"format_id":"bestaudio","vcodec":"none","acodec":"aac"}
        ]}"#,
        )
        .unwrap();
        assert_eq!(
            select_format(&metadata, "best", true).unwrap(),
            "best*[format_id=best]+best*[format_id=bestaudio]"
        );
        assert_eq!(
            select_format(&metadata, "mp4", false).unwrap(),
            "best*[format_id=mp4]"
        );
    }
}
