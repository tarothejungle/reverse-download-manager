//! HLS media playlist support.
//!
//! Plain MPEG-TS media playlists, no encryption or variant selection.
//!
//! Validation:
//! 1. HTTP success.
//! 2. Content type is one of the two HLS MIME types (prefix compare,
//!    case-insensitive); otherwise the body is accepted only when
//!    `Content-Length <= 2 MiB`.
//! 3. The playlist parses into at least one segment (lenient parser).
//! 4. No `#EXT-X-KEY` with `METHOD != NONE`.
//! 5. Segment tasks check MPEG-TS framing while streaming.

use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE};

use crate::error::EngineError;
use crate::models::DownloadItem;

/// Largest body accepted without an HLS content type.
const MAX_PLAYLIST_SIZE: u64 = 2 * 1024 * 1024;

/// Content types accepted as HLS playlists.
const HLS_CONTENT_TYPES: [&str; 2] = ["application/x-mpegurl", "application/vnd.apple.mpegurl"];

#[derive(Clone, Debug)]
pub struct PlaylistSegment {
    pub uri: String,
    pub duration: f64,
}

#[derive(Clone, Debug)]
pub struct Playlist {
    pub media_sequence: i64,
    pub segments: Vec<PlaylistSegment>,
    pub encrypted: bool,
}

/// Parses a media playlist leniently: unknown
/// tags are ignored, an `#EXTINF` without a following URI is dropped.
pub fn parse_playlist(text: &str) -> Result<Playlist, EngineError> {
    let mut media_sequence: i64 = 0;
    let mut segments = Vec::new();
    let mut encrypted = false;
    let mut pending_duration: Option<f64> = None;

    // A leading UTF-8 BOM is common and harmless.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            media_sequence = rest.trim().parse().map_err(|_| {
                EngineError::HlsUnsupported(format!("invalid media sequence: {}", rest.trim()))
            })?;
        } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let value = rest.split(',').next().unwrap_or("").trim();
            pending_duration = value.parse().ok();
        } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            if let Some(method) = key_method(rest) {
                if !method.eq_ignore_ascii_case("NONE") {
                    encrypted = true;
                }
            }
        } else if line.starts_with("#EXT-X-STREAM-INF:") || line.starts_with("#EXT-X-MAP:") || line.starts_with("#EXT-X-BYTERANGE:") {
            return Err(EngineError::HlsUnsupported("Playlist varian, segmen inisialisasi, dan rentang byte belum didukung.".into()));
        } else if line.starts_with('#') {
            continue;
        } else {
            segments.push(PlaylistSegment {
                uri: line.to_owned(),
                duration: pending_duration.take().unwrap_or(0.0),
            });
        }
    }

    Ok(Playlist {
        media_sequence,
        segments,
        encrypted,
    })
}

fn key_method(attrs: &str) -> Option<&str> {
    attrs.split(',').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        if key.trim().eq_ignore_ascii_case("METHOD") {
            Some(value.trim().trim_matches('"'))
        } else {
            None
        }
    })
}

/// Resolves a segment URI against the playlist URL (absolute URIs win).
pub fn resolve_url(playlist_url: &str, uri: &str) -> Result<reqwest::Url, EngineError> {
    if let Ok(url) = reqwest::Url::parse(uri) {
        return Ok(url);
    }
    reqwest::Url::parse(playlist_url)
        .and_then(|base| base.join(uri.trim()))
        .map_err(|e| EngineError::HlsUnsupported(format!("invalid segment url {uri:?}: {e}")))
}

fn content_type_is_hls(content_type: &str) -> bool {
    let value = content_type.trim().as_bytes();
    HLS_CONTENT_TYPES.iter().any(|expected| {
        value.len() >= expected.len()
            && value[..expected.len()].eq_ignore_ascii_case(expected.as_bytes())
    })
}

/// Downloads and validates the media playlist for `item`.
pub async fn fetch_playlist(
    client: &reqwest::Client,
    item: &DownloadItem,
) -> Result<Playlist, EngineError> {
    let mut builder = client.get(&item.url);
    for (k, v) in &item.headers {
        if k.eq_ignore_ascii_case("host") {
            continue;
        }
        builder = builder.header(k, v);
    }

    let response = builder.send().await?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(EngineError::BadStatus(status));
    }

    let headers = response.headers();
    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let content_length: Option<u64> = headers
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok());

    let compatible = content_type
        .as_deref()
        .map(content_type_is_hls)
        .unwrap_or(false);
    if !compatible {
        let lenient_ok = matches!(content_length, Some(len) if len <= MAX_PLAYLIST_SIZE);
        if !lenient_ok {
            let reason = match &content_type {
                Some(ct) => format!("content type is not hls compatible: {ct}"),
                None => "no content type is provided".to_owned(),
            };
            return Err(EngineError::HlsUnsupported(reason));
        }
    }

    let base = response.url().to_string();
    let bytes = response.bytes().await?;
    let text = String::from_utf8_lossy(&bytes);
    let mut playlist = parse_playlist(&text)?;

    if playlist.segments.is_empty() {
        return Err(EngineError::HlsUnsupported(
            "playlist has no segments".to_owned(),
        ));
    }

    if playlist.encrypted {
        return Err(EngineError::HlsUnsupported(
            "encrypted HLS playlists are not supported".to_owned(),
        ));
    }

    if base != item.url {
        for segment in &mut playlist.segments {
            segment.uri = resolve_url(&base, &segment.uri)?.to_string();
        }
    }
    Ok(playlist)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_media_playlist() {
        let text = "#EXTM3U\n\
                    #EXT-X-VERSION:3\n\
                    #EXT-X-TARGETDURATION:10\n\
                    #EXT-X-MEDIA-SEQUENCE:42\n\
                    #EXTINF:9.009,\n\
                    seg-42.ts\n\
                    #EXTINF:8.5,\n\
                    ../other/seg-43.ts\n";
        let playlist = parse_playlist(text).unwrap();
        assert_eq!(playlist.media_sequence, 42);
        assert_eq!(playlist.segments.len(), 2);
        assert_eq!(playlist.segments[0].uri, "seg-42.ts");
        assert!((playlist.segments[0].duration - 9.009).abs() < 1e-9);
        assert!((playlist.segments[1].duration - 8.5).abs() < 1e-9);
        assert!(!playlist.encrypted);
    }

    #[test]
    fn detects_encryption_and_ignores_unknown_tags() {
        let text = "#EXTM3U\n\
                    #EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n\
                    #EXT-X-PROGRAM-DATE-TIME:2026-01-01T00:00:00Z\n\
                    #EXTINF:4,\n\
                    a.ts\n";
        let playlist = parse_playlist(text).unwrap();
        assert!(playlist.encrypted);
        assert_eq!(playlist.segments.len(), 1);

        let plain = parse_playlist("#EXT-X-KEY:METHOD=NONE\n#EXTINF:4,\na.ts\n").unwrap();
        assert!(!plain.encrypted);
    }

    #[test]
    fn resolves_relative_segments() {
        let url = resolve_url("http://host/a/b/list.m3u8", "seg.ts").unwrap();
        assert_eq!(url.as_str(), "http://host/a/b/seg.ts");
        let url = resolve_url("http://host/a/b/list.m3u8", "/root/seg.ts").unwrap();
        assert_eq!(url.as_str(), "http://host/root/seg.ts");
        let url = resolve_url("http://host/a/b/list.m3u8", "https://cdn/seg.ts").unwrap();
        assert_eq!(url.as_str(), "https://cdn/seg.ts");
    }

    #[test]
    fn content_type_prefix_matching() {
        assert!(content_type_is_hls("application/x-mpegURL"));
        assert!(content_type_is_hls(
            "application/vnd.apple.mpegurl; charset=utf-8"
        ));
        assert!(!content_type_is_hls("text/html"));
        assert!(!content_type_is_hls("application/json"));
    }
}
