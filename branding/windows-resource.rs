// Shared build script for Windows executable identity; no build dependency needed.
fn main() {
    println!("cargo:rerun-if-changed=../../branding/rdlm.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let numeric = format!("{},0", version.replace('.', ","));
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let icon = std::fs::canonicalize("../../branding/rdlm.ico").unwrap();
    let icon = icon.to_string_lossy().replace('\\', "/").replace("//?/", "");
    let rc = format!(r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
    VALUE "FileDescription", "RDM - Reverse Download Manager\0"
    VALUE "ProductName", "RDM - Reverse Download Manager\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#);
    std::fs::write(out.join("rdlm.rc"), rc).unwrap();
    let object = out.join("rdlm-resource.o");
    let status = std::process::Command::new("windres")
        .arg(out.join("rdlm.rc")).arg("-O").arg("coff").arg("-o").arg(&object)
        .status().expect("Windows resource build requires MinGW windres on PATH");
    assert!(status.success(), "Windows resource compilation failed");
    println!("cargo:rustc-link-arg-bins={}", object.display());
}
