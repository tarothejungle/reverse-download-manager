//! Sandbox-only fixture. RDM_JOB_FIXTURE_DIR must name a private directory.

use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn signal_ready(dir: &std::path::Path, name: &str) {
    let ready = dir.join(format!("{name}-ready"));
    let temporary = dir.join(format!("{name}-ready.tmp"));
    std::fs::write(&temporary, std::process::id().to_string()).unwrap();
    std::fs::rename(temporary, ready).unwrap();
}

fn main() {
    let role = std::env::args().nth(1);
    let dir = if matches!(
        role.as_deref(),
        Some(
            "environment"
                | "isolated-leader"
                | "isolated-child"
                | "capture"
                | "successful-family"
                | "successful-child"
                | "gated-family"
                | "gated-child"
                | "family-leader"
                | "family-child"
                | "family-grandchild"
        )
    ) {
        PathBuf::from(std::env::var_os("TEMP").expect("fixture temporary directory"))
    } else {
        PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").expect("fixture directory"))
    };
    assert!(dir.is_absolute() && dir.is_dir());
    match role.as_deref() {
        Some("leader") => {
            let _child = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("child")
                .spawn()
                .unwrap();
            std::fs::write(dir.join("leader-ready"), b"ready").unwrap();
            let deadline = Instant::now() + Duration::from_secs(30);
            while !dir.join("leader-exit").exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(dir.join("leader-exit").exists());
        }
        Some("child") => {
            let _grandchild = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("grandchild")
                .spawn()
                .unwrap();
            signal_ready(&dir, "child");
            loop {
                std::thread::sleep(Duration::from_millis(100));
                std::fs::write(dir.join("child-active"), b"active").unwrap();
            }
        }
        Some("grandchild") => {
            signal_ready(&dir, "grandchild");
            loop {
                std::thread::sleep(Duration::from_millis(100));
                std::fs::write(dir.join("grandchild-active"), b"active").unwrap();
            }
        }
        Some("arguments") => {
            let mut bytes = Vec::new();
            for argument in std::env::args_os().skip(2) {
                let wide: Vec<u16> = argument.encode_wide().collect();
                bytes.extend_from_slice(&(wide.len() as u32).to_le_bytes());
                for unit in wide {
                    bytes.extend_from_slice(&unit.to_le_bytes());
                }
            }
            std::fs::write(dir.join("arguments.bin"), bytes).unwrap();
        }
        Some("environment") => {
            let mut names: Vec<_> = std::env::vars_os()
                .map(|(name, _)| name.to_string_lossy().to_ascii_uppercase())
                .collect();
            names.sort();
            std::fs::write(dir.join("environment.txt"), names.join("\n")).unwrap();
        }
        Some("capture") => {
            use std::io::{Read, Write};
            let mut input = Vec::new();
            std::io::stdin().read_to_end(&mut input).unwrap();
            assert!(input.is_empty());
            std::io::stdout()
                .write_all(b"captured fixture output")
                .unwrap();
            std::io::stderr()
                .write_all(b"discarded fixture error")
                .unwrap();
        }
        Some("successful-family") => {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("successful-child")
                .status()
                .unwrap();
            assert!(status.success());
        }
        Some("successful-child") => {}
        Some("gated-family") => {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("gated-child")
                .status()
                .unwrap();
            assert!(status.success());
        }
        Some("gated-child") => {
            signal_ready(&dir, "gated-child");
            let deadline = Instant::now() + Duration::from_secs(30);
            while !dir.join("gated-release").exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(dir.join("gated-release").exists());
        }
        Some("family-leader") | Some("family-child") => {
            let next = if role.as_deref() == Some("family-leader") {
                "family-child"
            } else {
                "family-grandchild"
            };
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .arg(next)
                .spawn()
                .unwrap();
            if role.as_deref() == Some("family-child") {
                signal_ready(&dir, "family-child");
            }
            assert!(child.wait().unwrap().success());
        }
        Some("family-grandchild") => {
            signal_ready(&dir, "family-grandchild");
            let deadline = Instant::now() + Duration::from_secs(30);
            while !dir.join("family-release").exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(dir.join("family-release").exists());
        }
        Some("isolated-leader") => {
            let _child = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("isolated-child")
                .spawn()
                .unwrap();
            loop {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Some("isolated-child") => {
            signal_ready(&dir, "isolated");
            loop {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        _ => panic!("unknown fixture role"),
    }
}
