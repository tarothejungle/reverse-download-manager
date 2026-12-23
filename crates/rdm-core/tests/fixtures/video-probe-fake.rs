use std::io::{self, Write};
use std::time::Duration;

fn main() {
    assert_eq!(std::env::var_os("PATH"), Some(std::ffi::OsString::new()));
    let url = std::env::args().last().unwrap_or_default();
    if url == "fixture-child" {
        let marker =
            std::path::PathBuf::from(std::env::var_os("TEMP").unwrap()).join("probe-child-pid");
        let temporary = marker.with_extension("tmp");
        std::fs::write(&temporary, std::process::id().to_string()).unwrap();
        std::fs::rename(temporary, marker).unwrap();
        std::thread::sleep(Duration::from_secs(30));
    } else if url.ends_with("/descendant") {
        let _child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("fixture-child")
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_secs(30));
    } else if url.ends_with("/timeout") {
        std::thread::sleep(Duration::from_secs(10));
    } else if url.ends_with("/oversized") {
        let block = [b'x'; 8192];
        let mut out = io::stdout().lock();
        for _ in 0..1100 {
            if out.write_all(&block).is_err() {
                break;
            }
        }
    } else if url.ends_with("/error") {
        eprintln!("sensitive-error-contents");
        std::process::exit(1);
    } else {
        println!("{{\"title\":\"Fixture\",\"formats\":[{{\"format_id\":\"1\",\"vcodec\":\"avc\",\"acodec\":\"aac\"}}]}}");
    }
}
