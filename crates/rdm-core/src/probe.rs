//! HTTP probe: a `GET` with `Range: bytes=0-255`, not a `HEAD`.
//! Resume support requires a `206` response **plus** size information
//! (`Content-Range` total), not merely `Accept-Ranges`.

use std::collections::BTreeMap;

use crate::error::EngineError;

pub struct ProbeResult {
    pub filename: Option<String>,
    /// Total size when the response exposes one.
    pub size: Option<u64>,
    pub etag: Option<String>,
    /// Server answered the ranged probe with 206 + Content-Range total.
    pub resume_ranges: bool,
}

fn total_from_content_range(value: &str) -> Option<u64> {
    // "bytes 0-255/<total>"; total may be "*"
    let total = value.rsplit('/').next()?;
    if total.trim() == "*" {
        return None;
    }
    total.trim().parse().ok()
}

fn parse_etag(value: &str) -> Option<String> {
    let v = value.trim();
    if v.is_empty() {
        None
    } else {
        Some(v.to_owned())
    }
}

fn disposition_filename(value: &str) -> Option<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let (mut quoted, mut escaped) = (false, false);
    for ch in value.chars() {
        if escaped {
            field.push(ch);
            escaped = false;
        } else if quoted && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        } else if ch == ';' && !quoted {
            fields.push(std::mem::take(&mut field));
        } else {
            field.push(ch);
        }
    }
    if quoted || escaped {
        return None;
    }
    fields.push(field);
    let mut plain = None;
    for field in fields.iter().skip(1) {
        let Some((key, value)) = field.split_once('=') else {
            continue;
        };
        let value = value.trim();
        if key.trim().eq_ignore_ascii_case("filename*") {
            let mut parts = value.splitn(3, '\'');
            if !parts.next().unwrap_or("").eq_ignore_ascii_case("utf-8") {
                continue;
            }
            let (Some(_language), Some(encoded)) = (parts.next(), parts.next()) else {
                continue;
            };
            let mut decoded = Vec::new();
            let mut bytes = encoded.bytes();
            let mut valid = true;
            while let Some(byte) = bytes.next() {
                if byte == b'%' {
                    let pair = [bytes.next().unwrap_or(0), bytes.next().unwrap_or(0)];
                    let hex = std::str::from_utf8(&pair).ok();
                    match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                        Some(byte) => decoded.push(byte),
                        None => {
                            valid = false;
                            break;
                        }
                    }
                } else {
                    decoded.push(byte);
                }
            }
            if valid {
                if let Ok(name) = String::from_utf8(decoded) {
                    if !name.trim().is_empty() {
                        return Some(name);
                    }
                }
            }
        } else if key.trim().eq_ignore_ascii_case("filename") && !value.is_empty() {
            plain = Some(value.to_owned());
        }
    }
    plain
}

#[cfg(test)]
mod filename_tests {
    use super::disposition_filename;

    #[test]
    fn parses_server_names_and_prefers_utf8_extended_parameter() {
        for (header, expected) in [
            ("attachment; filename=app.zip", Some("app.zip")),
            (
                "attachment; filename=\"app; backup.zip\"",
                Some("app; backup.zip"),
            ),
            (
                "attachment; filename=app.zip; filename*=UTF-8''laporan%20baru.zip",
                Some("laporan baru.zip"),
            ),
            (
                "attachment; filename*=UTF-8''laporan%20baru.zip; filename=app.zip",
                Some("laporan baru.zip"),
            ),
            (
                "attachment; filename=app.zip; filename*=UTF-8''bad%ZZ.zip",
                Some("app.zip"),
            ),
            (
                "attachment; filename=app.zip; filename*=UTF-8",
                Some("app.zip"),
            ),
            ("attachment; filename=\"unterminated", None),
        ] {
            assert_eq!(disposition_filename(header).as_deref(), expected);
        }
    }
}

async fn require_file(
    response: reqwest::Response,
    extra_headers: &BTreeMap<String, String>,
    url: &str,
) -> Result<reqwest::Response, EngineError> {
    match validate_file_response(&response, url) {
        Ok(()) => Ok(response),
        Err(EngineError::UnexpectedHtml) => Err(EngineError::UnexpectedHtmlDetail(
            html_detail(response, extra_headers, url).await,
        )),
        Err(error) => Err(error),
    }
}

/// Sends a form once and keeps the response: it already carries the file.
pub async fn submit_form(
    client: &reqwest::Client,
    url: &str,
    extra_headers: &BTreeMap<String, String>,
    body: &str,
) -> Result<(ProbeResult, reqwest::Response), EngineError> {
    let mut request = client.post(url).body(body.to_owned());
    for (k, v) in extra_headers {
        if !["host", "range", "content-type", "content-length"].iter().any(|own| k.eq_ignore_ascii_case(own)) {
            request = request.header(k, v);
        }
    }
    let request = request.header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    let response = crate::redirect::send(request)
        .await
        .map_err(|e| EngineError::ProbeTransport(crate::redirect::reason(e)))?;
    let response = require_file(response, extra_headers, url).await?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) || status == 206 {
        return Err(EngineError::ProbeFailed(status));
    }
    let size = response
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());
    let filename = response
        .headers()
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(disposition_filename);
    Ok((ProbeResult { filename, size, etag: None, resume_ranges: false }, response))
}

pub async fn probe(
    client: &reqwest::Client,
    url: &str,
    extra_headers: &BTreeMap<String, String>,
) -> Result<ProbeResult, EngineError> {
    let request = || {
        let mut builder = client.get(url);
        for (k, v) in extra_headers {
            if !k.eq_ignore_ascii_case("host") && !k.eq_ignore_ascii_case("range") {
                builder = builder.header(k, v);
            }
        }
        builder
    };
    let transport = |e| EngineError::ProbeTransport(crate::redirect::reason(e));
    // Some CDNs close the connection on a short Range. Retry once without it.
    let ranged = crate::redirect::send(request().header(reqwest::header::RANGE, "bytes=0-255")).await;
    let plain = match &ranged {
        Ok(r) => r.status().as_u16() == 416,
        Err((e, _)) => e.is_request() && !e.is_connect() && !e.is_timeout(),
    };
    let response = if plain {
        drop(ranged);
        crate::redirect::send(request()).await.map_err(transport)?
    } else {
        ranged.map_err(transport)?
    };
    let status = response.status().as_u16();
    let response = require_file(response, extra_headers, url).await?;

    let headers = response.headers();
    let filename = headers
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|value| value.to_str().ok())
        .and_then(disposition_filename);
    let etag = headers
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_etag);
    let content_length: Option<u64> = headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());

    if status == 206 {
        if plain { return Err(EngineError::ProbeFailed(status)); }
        let total = headers
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .filter(|value| value.trim_start().starts_with("bytes 0-"))
            .and_then(total_from_content_range)
            .filter(|total| *total > 0);
        if let Some(total) = total {
            // Body is a 256-byte range preview; drop it.
            return Ok(ProbeResult {
                filename,
                size: Some(total),
                etag,
                resume_ranges: true,
            });
        }
        // 206 without a parseable total: fall back to reporting as
        // non-resumable, consistent with requiring full-size info to resume.
        return Err(EngineError::ProbeFailed(status));
    }

    if (200..300).contains(&status) {
        return Ok(ProbeResult {
            filename,
            size: content_length,
            etag,
            resume_ranges: false,
        });
    }

    Err(EngineError::ProbeFailed(status))
}

/// Short, secret-free description of a rejected HTML response so the user
/// can tell a login redirect from a blocked request without re-sending
/// cookies anywhere. Cookie values, URLs and body text are never included.
async fn html_detail(
    mut response: reqwest::Response,
    request_headers: &BTreeMap<String, String>,
    requested: &str,
) -> String {
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-")
        .split(';')
        .next()
        .unwrap_or("-")
        .trim()
        .to_owned();
    let final_host = response.url().host_str().unwrap_or("-").to_owned();
    let requested_host = reqwest::Url::parse(requested)
        .ok()
        .and_then(|value| value.host_str().map(str::to_owned))
        .unwrap_or_default();
    let cookie_count: usize = request_headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("cookie"))
        .map(|(_, value)| value.split(';').filter(|part| part.contains('=')).count())
        .sum();
    let sent_referer = request_headers
        .keys()
        .any(|name| name.eq_ignore_ascii_case("referer"));

    let mut body = Vec::new();
    while body.len() < 8192 {
        match tokio::time::timeout(std::time::Duration::from_secs(3), response.chunk()).await {
            Ok(Ok(Some(chunk))) => body.extend_from_slice(&chunk),
            _ => break,
        }
    }
    let text = String::from_utf8_lossy(&body);
    let lower = text.to_ascii_lowercase();
    let mut marks: Vec<String> = Vec::new();
    if lower.contains("cpsession") || lower.contains("cpanel login") {
        marks.push("halaman login cPanel".into());
    } else if lower.contains("sign in") || lower.contains("log in") || lower.contains("masuk") {
        marks.push("halaman login".into());
    }
    if lower.contains("security token") || lower.contains("token is not valid") {
        marks.push("token tidak valid".into());
    }
    if lower.contains("mod_security")
        || lower.contains("not acceptable")
        || lower.contains("blocked")
    {
        marks.push("permintaan diblokir".into());
    }
    if let Some(start) = lower.find("<title") {
        if let Some(open) = lower[start..].find('>') {
            let from = start + open + 1;
            if let Some(end) = lower[from..].find("</title") {
                let title: String = text[from..from + end]
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || " -_.|()".contains(*c))
                    .take(60)
                    .collect();
                let title = title.trim();
                if !title.is_empty() {
                    marks.push(title.to_owned());
                }
            }
        }
    }
    let host_note = if final_host == requested_host || requested_host.is_empty() {
        String::new()
    } else {
        format!(", dialihkan ke {final_host}")
    };
    format!(
        "HTTP {status}, {content_type}{host_note}, cookie terkirim: {cookie_count}, referer: {}{}",
        if sent_referer { "ya" } else { "tidak" },
        if marks.is_empty() {
            String::new()
        } else {
            format!(", penanda: {}", marks.join(" / "))
        }
    )
}

/// Reject interstitials without banning intentional downloads of HTML pages.
pub(crate) fn validate_file_response(
    response: &reqwest::Response,
    requested: &str,
) -> Result<(), EngineError> {
    let html = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("text/html")
        })
        .unwrap_or(false);
    if !html {
        return Ok(());
    }
    let source = reqwest::Url::parse(requested).ok();
    let google = source
        .as_ref()
        .and_then(|u| u.host_str())
        .map(|h| matches!(h, "drive.google.com" | "drive.usercontent.google.com"))
        .unwrap_or(false);
    let login = response.url().host_str() == Some("accounts.google.com");
    let attachment = response
        .headers()
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_ascii_lowercase().starts_with("attachment"))
        .unwrap_or(false);
    let html_url = source
        .as_ref()
        .map(|u| {
            let path = u.path().to_ascii_lowercase();
            path.ends_with(".html") || path.ends_with(".htm")
        })
        .unwrap_or(false);
    if google || login || (!attachment && !html_url) {
        return Err(EngineError::UnexpectedHtml);
    }
    Ok(())
}
