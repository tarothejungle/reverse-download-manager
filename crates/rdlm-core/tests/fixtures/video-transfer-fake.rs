use std::path::PathBuf;

fn main() {
    assert_eq!(std::env::var_os("PATH"), Some(std::ffi::OsString::new()));
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let position = args.iter().position(|arg| arg == "--paths").unwrap();
    let stage = PathBuf::from(&args[position + 1]);
    assert!(args.iter().any(|arg| arg == "--no-overwrites"));
    let url = args.last().unwrap().to_string_lossy();
    assert!(url.starts_with("https://example.invalid/"));
    if url.ends_with("/failure") {
        std::fs::write(stage.join("video.mp4.part"), b"incomplete").unwrap();
        eprintln!("sensitive fixture error");
        std::process::exit(1);
    }
    if url.ends_with("/failure-after-output") {
        std::fs::write(stage.join("video.mp4"), b"incomplete").unwrap();
        std::process::exit(1);
    }
    std::fs::write(stage.join("video.mp4"), b"fixture video").unwrap();
}
