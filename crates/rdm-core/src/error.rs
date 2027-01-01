use thiserror::Error;

/// Errors raised while adding an item.
#[derive(Debug, Error)]
pub enum AddError {
    #[error("invalid url: {0}")]
    InvalidUrl(String),
    #[error("only http/https urls are supported: {0}")]
    UnsupportedScheme(String),
    #[error("a file already exists at {0}")]
    FileExists(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("storage error: {0}")]
    Storage(String),
}

/// Engine failures that map to the two-level retry state machine.
#[derive(Debug, Error)]
pub enum EngineError {
    #[error("Aplikasi sedang ditutup; antrean tidak dapat dimulai.")]
    ShuttingDown,
    #[error("invalid setting: {0}")]
    InvalidSetting(String),
    #[error("item {0} is being removed")]
    Removing(u64),
    #[error("Server mengirim halaman HTML, bukan file yang diminta. URL mungkin halaman perantara, sesi login belum ikut terkirim, atau tautan kedaluwarsa. Periksa URL file final dan gunakan sesi browser untuk host tujuan jika diperlukan. Rincian: {0}")]
    UnexpectedHtmlDetail(String),
    #[error("Server mengirim halaman HTML, bukan file yang diminta. URL mungkin halaman perantara, sesi login belum ikut terkirim, atau tautan kedaluwarsa. Periksa URL file final dan gunakan sesi browser untuk host tujuan jika diperlukan.")]
    UnexpectedHtml,
    /// Cooperative pause (cancel token); paused state is persisted.
    #[error("paused")]
    Cancelled,
    #[error("item {0} not found")]
    NotFound(u64),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("HTTP: {}", request_reason(.0))]
    Request(#[from] reqwest::Error),
    #[error("Pemeriksaan file gagal: {0}")]
    ProbeTransport(String),
    #[error("Pemeriksaan file gagal (HTTP {0})")]
    ProbeFailed(u16),
    #[error("Koneksi terputus. Formulir tidak dikirim ulang otomatis; ulangi unduhan dari halaman aslinya.")]
    FormInterrupted,
    #[error("Isi formulir tidak disimpan setelah RDM ditutup. Ulangi unduhan dari halaman aslinya.")]
    FormMissing,
    #[error("server rejected request with status {0}")]
    BadStatus(u16),
    #[error("server stopped supporting range requests mid-download")]
    RangeDropped,
    #[error("stored size {0} != server size {1}, restarting")]
    SizeChanged(u64, u64),
    #[error("etag changed on the server, restarting")]
    EtagChanged,
    #[error("Transfer bagian {0} gagal setelah {1} percobaan: {2}")]
    PartExhausted(i32, u32, String),
    #[error("segment {0} failed after {1} attempts: {2}")]
    SegmentExhausted(i64, u32, String),
    #[error("unsupported HLS playlist: {0}")]
    HlsUnsupported(String),
    #[error("server sent {0} bytes, expected {1}")]
    ShortBody(u64, u64),
    #[error("destination unavailable: {0}")]
    DestinationUnavailable(String),
    #[error("storage error: {0}")]
    Storage(String),
}

// Never persist raw transport errors: they may contain signed URLs.
pub(crate) fn request_reason(error: &reqwest::Error) -> &'static str {
    use std::error::Error;
    use std::io::ErrorKind;
    if error.is_timeout() { return "Waktu tunggu koneksi habis."; }
    if error.is_redirect() { return "Pengalihan URL ditolak atau terlalu banyak."; }
    if error.is_builder() { return "URL atau header HTTP tidak valid."; }
    let mut cause = error.source();
    while let Some(err) = cause {
        if let Some(io) = err.downcast_ref::<std::io::Error>() {
            match io.kind() {
                ErrorKind::ConnectionRefused => return "Koneksi ditolak server.",
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe => return "Koneksi terputus.",
                ErrorKind::UnexpectedEof => return "Koneksi ditutup sebelum respons lengkap.",
                _ => {}
            }
        }
        let text = err.to_string().to_ascii_lowercase();
        if text.contains("certificate") { return certificate_reason(&text); }
        if text.contains("dns error") || text.contains("lookup address") { return "Alamat server tidak ditemukan (DNS)."; }
        if text.contains("before message completed") { return "Koneksi ditutup sebelum respons lengkap."; }
        cause = err.source();
    }
    if error.is_connect() { "Koneksi ke server gagal." }
    else if error.is_body() || error.is_decode() { "Data respons gagal dibaca." }
    else { "Permintaan HTTP gagal dikirim." }
}

fn certificate_reason(text: &str) -> &'static str {
    if text.contains("unknownissuer") {
        "TLS: penerbit tidak dipercaya atau rantai sertifikat tidak lengkap."
    } else if text.contains("notvalidforname") || text.contains("not valid for name") {
        "TLS: nama server tidak cocok dengan sertifikat."
    } else if text.contains("notvalidyet") {
        "TLS: sertifikat belum berlaku. Periksa tanggal dan jam perangkat."
    } else if text.contains("expired") {
        "TLS: sertifikat kedaluwarsa. Periksa tanggal dan jam perangkat."
    } else if text.contains("revoked") {
        "TLS: sertifikat telah dicabut."
    } else {
        "Verifikasi sertifikat TLS gagal."
    }
}

#[test]
fn tls_messages_hide_server_details() {
    for (reason, expected) in [("unknownissuer", "penerbit"), ("notvalidfornamecontext", "nama server"),
        ("expiredcontext", "kedaluwarsa"), ("notvalidyetcontext", "belum berlaku"), ("revoked", "dicabut"), ("other", "gagal")] {
        let message = certificate_reason(&format!("invalid peer certificate: {reason} private.test"));
        assert!(message.contains(expected) && !message.contains("private.test"));
    }
}

impl EngineError {
    /// Whether recovering from this error must discard part progress
    /// (resume validation failed or range support was lost).
    pub fn needs_reset(&self) -> bool {
        matches!(
            self,
            EngineError::RangeDropped
                | EngineError::SizeChanged(_, _)
                | EngineError::EtagChanged
                | EngineError::PartExhausted(..)
        )
    }
}
