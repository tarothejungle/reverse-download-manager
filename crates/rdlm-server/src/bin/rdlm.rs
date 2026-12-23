//! CLI client. Talks to a running headless/GUI
//! instance over the single-instance RPC; reports "not running"
//! instead of waking the app; the caller starts `rdlm-server` themselves.

use serde_json::json;
use std::path::{Path, PathBuf};

use rdlm_server::config::default_config_dir;
use rdlm_server::proto::NewDownloadTask;
use rdlm_server::rpc::RpcClient;
use rdlm_server::torrent_review::{ReviewError, TorrentReviewRequest, MAX_SOURCE_BYTES};

fn usage() -> String {
    "usage: rdlm <command>\n\
     \x20 ping\n\
     \x20 list\n\
     \x20 add <url> [--folder F] [--name N] [--connect <url> (= --start) ]\n\
     \x20 torrent <sumber> (tinjauan di GUI, tidak otomatis mulai)\n\
     \x20 start <id>\n\
     \x20 pause <id>\n\
     \x20 resume <id>\n\
     \x20 remove <id> [--delete-file]\n\
     \x20 exit"
        .to_owned()
}

struct Args {
    positional: Vec<String>,
    flags: std::collections::HashMap<String, String>,
}

fn parse_args(argv: &[String]) -> Args {
    let mut positional = Vec::new();
    let mut flags = std::collections::HashMap::new();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        if arg == "--delete-file" {
            flags.insert("delete-file".to_owned(), "true".to_owned());
        } else if arg.starts_with("--") {
            if let Some(value) = argv.get(i + 1) {
                flags.insert(arg.clone(), value.clone());
                i += 1;
            } else {
                flags.insert(arg.clone(), "true".to_owned());
            }
        } else {
            positional.push(arg.clone());
        }
        i += 1;
    }
    Args { positional, flags }
}

fn parse_torrent_args(argv: &[String], cwd: &Path) -> Result<TorrentReviewRequest, String> {
    let [source] = argv else {
        return Err("Gunakan `rdlm torrent <sumber>` tanpa opsi start, folder, atau policy.".into());
    };
    if source.starts_with("--") || source.is_empty() || source.len() > MAX_SOURCE_BYTES
        || source.trim() != source || source.chars().any(char::is_control)
    {
        return Err(ReviewError::InvalidSource.to_string());
    }
    let source = if source.starts_with("https://") || source.starts_with("magnet:") {
        source.clone()
    } else {
        if source.contains("://") { return Err(ReviewError::InvalidSource.to_string()); }
        let path = Path::new(source);
        let absolute = if path.is_absolute() { path.to_owned() } else { cwd.join(path) };
        // Lexical conversion only: the source is not canonicalized, opened, or checked for existence.
        absolute.into_os_string().into_string().map_err(|_| "Path sumber bukan UTF-8.".to_owned())?
    };
    let request = TorrentReviewRequest { source };
    request.validate().map_err(|error| error.to_string())?;
    Ok(request)
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() {
        eprintln!("{}", usage());
        std::process::exit(2);
    }
    if let Err(code) = run(argv).await {
        std::process::exit(code);
    }
}

async fn run(argv: Vec<String>) -> Result<(), i32> {
    let config_dir: PathBuf = std::env::var_os("RDLM_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(default_config_dir);

    let command = argv[0].as_str();
    let args = parse_args(&argv[1..]);

    if command == "help" || command == "--help" {
        println!("{}", usage());
        return Ok(());
    }

    let torrent_request = if command == "torrent" {
        let cwd = std::env::current_dir().map_err(|error| {
            eprintln!("rdlm: folder kerja tidak tersedia: {error}");
            2
        })?;
        match parse_torrent_args(&argv[1..], &cwd) {
            Ok(request) => Some(request),
            Err(error) => { eprintln!("rdlm: {error}"); return Err(2); }
        }
    } else { None };

    let mut client = match RpcClient::connect(&config_dir).await {
        Ok(client) => client,
        Err(e) => {
            eprintln!("rdlm: cannot reach running instance: {e}");
            if command == "torrent" {
                eprintln!("rdlm: buka GUI RDM dahulu. Mode headless tidak menerima torrent.");
            } else {
                eprintln!("rdlm: start one with `rdlm-server`");
            }
            return Err(3);
        }
    };

    macro_rules! call {
        ($method:expr, $params:expr) => {
            match client.call($method, $params).await {
                Ok(Ok(result)) => result,
                Ok(Err(e)) => {
                    eprintln!("rdlm: {e}");
                    return Err(1);
                }
                Err(e) => {
                    eprintln!("rdlm: rpc transport: {e}");
                    return Err(1);
                }
            }
        };
    }

    match command {
        "torrent" => {
            let request = torrent_request.expect("torrent arguments validated before connecting");
            let receipt = call!("submitTorrentForReview", serde_json::to_value(request).expect("review request serializes"));
            println!("{receipt}");
            eprintln!("Kiriman menunggu Pakai atau Buang di GUI RDM. Metadata dan jaringan belum dimulai.");
        }
        "ping" | "isReady" => {
            let result = call!("isReady", json!({}));
            println!("{result}");
        }
        "list" => {
            let items = call!("showDownload", json!({"ids": []}));
            println!(
                "{}",
                serde_json::to_string_pretty(&items).unwrap_or_default()
            );
        }
        "start" => {
            let id = parse_id(&args);
            let _ = call!("resumeDownload", json!({"ids": [id]}));
            println!("started {id}");
        }
        "pause" => {
            let id = parse_id(&args);
            let _ = call!("pauseDownload", json!({"ids": [id]}));
            println!("paused {id}");
        }
        "resume" => {
            let id = parse_id(&args);
            let _ = call!("resumeDownload", json!({"ids": [id]}));
            println!("resumed {id}");
        }
        "remove" => {
            let id = parse_id(&args);
            let also = args.flags.contains_key("--delete-file");
            let _ = call!(
                "removeDownload",
                json!({"ids": [id], "alsoRemoveFile": also})
            );
            println!("removed {id}");
        }
        "exit" => {
            call!("exit", json!({}));
            println!("exit requested");
        }
        "add" => {
            let Some(url) = args.positional.first().cloned() else {
                eprintln!("{}", usage());
                return Err(2);
            };
            let folder = args.flags.get("--folder").cloned();
            let name = args.flags.get("--name").cloned();
            let start = args.flags.contains_key("--start");
            if start {
                // Direct create+start via the RPC `addDownload` method.
                let task = NewDownloadTask {
                    download_source: rdlm_server::proto::DownloadCredentials {
                        conflict_policy: None,
                        kind: default_kind(&url),
                        link: url,
                        headers: Default::default(),
                        download_page: None,
                        suggested_name: name.clone(),
                    },
                    folder,
                    name,
                    queue_id: None,
                    category_id: None,
                    start_download: true,
                    start_queue: false,
                };
                let params = serde_json::to_value(&task).unwrap_or_default();
                let added = call!("addDownload", params);
                println!("added {added}");
            } else {
                let credentials = rdlm_server::proto::DownloadCredentials {
                    conflict_policy: None,
                    kind: default_kind(&url),
                    link: url,
                    headers: Default::default(),
                    download_page: None,
                    suggested_name: name,
                };
                let envelope = rdlm_server::proto::AddDownloadsFromIntegration {
                    items: vec![credentials],
                    // Headless translation: no GUI to show, don't auto-start.
                    options: rdlm_server::proto::AddOptions {
                        folder: None,
                        silent_add: true,
                        silent_start: true,
                    },
                };
                let params = serde_json::to_value(&envelope).unwrap_or_default();
                call!("addDownloadByGui", params);
                println!("added");
            }
        }
        other => {
            eprintln!("rdlm: unknown command {other:?}\n{}", usage());
            return Err(2);
        }
    }
    Ok(())
}

fn parse_id(args: &Args) -> u64 {
    args.positional
        .first()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| {
            eprintln!("rdlm: missing id");
            std::process::exit(2);
        })
}

fn default_kind(url: &str) -> String {
    match rdlm_core::DownloadKind::infer(url) {
        rdlm_core::DownloadKind::Video => "video".to_owned(),
        rdlm_core::DownloadKind::Hls => "hls".to_owned(),
        rdlm_core::DownloadKind::Http => "http".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).into()).collect()
    }

    #[test]
    fn torrent_requires_exactly_one_source_and_has_no_execution_options() {
        let cwd = std::env::temp_dir();
        for values in [vec![], vec!["file.torrent", "other.torrent"],
            vec!["file.torrent", "--start"], vec!["--start", "file.torrent"],
            vec!["file.torrent", "--folder", "target"], vec!["file.torrent", "--policy", "seed"],
            vec!["--delete-file"], vec!["--"], vec![""]] {
            assert!(parse_torrent_args(&args(&values), &cwd).is_err(), "{values:?}");
        }
    }

    #[test]
    fn relative_torrent_path_becomes_absolute_without_opening_it() {
        let cwd = std::env::temp_dir().join("rdlm-cli-parser-missing-directory");
        let request = parse_torrent_args(&args(&["Metadata pilihan é.TORRENT"]), &cwd).unwrap();
        assert_eq!(PathBuf::from(request.source), cwd.join("Metadata pilihan é.TORRENT"));
        let absolute = cwd.join("absolute.torrent");
        assert_eq!(parse_torrent_args(&[absolute.display().to_string()], &cwd).unwrap().source, absolute.display().to_string());
        assert!(parse_torrent_args(&args(&["../outside.torrent"]), &cwd).is_err());
    }

    #[test]
    fn torrent_urls_and_magnets_are_preserved_and_invalid_sources_fail_locally() {
        let cwd = std::env::temp_dir();
        for source in ["https://127.0.0.1:1/metadata?token=fixture",
            "magnet:?xt=urn:btih:0123456789012345678901234567890123456789&dn=Fixture%20file"] {
            assert_eq!(parse_torrent_args(&args(&[source]), &cwd).unwrap().source, source);
        }
        for source in ["http://example.test/a.torrent", "file:///fixture.torrent", "ftp://example.test/a.torrent",
            "magnet:?xt=bad", "https://user:pass@example.test/file", "https://example.test/file#fragment",
            " https://example.test/file", "file.txt", "file.torrent\n"] {
            assert!(parse_torrent_args(&args(&[source]), &cwd).is_err(), "{source:?}");
        }
    }
}
