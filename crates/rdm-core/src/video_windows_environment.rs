//! Explicit environment for an isolated Windows video process.
//!
//! Callers must supply an OS-trusted Windows directory and a private, existing
//! scratch directory. This module neither creates nor protects those paths.
//! Compatibility with the bundled tools must be verified before production use.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

pub(crate) fn build(system_root: &Path, scratch: &Path) -> Result<Vec<u16>, &'static str> {
    if !system_root.is_absolute() || !scratch.is_absolute() {
        return Err("environment paths must be absolute");
    }
    let root: Vec<u16> = system_root.as_os_str().encode_wide().collect();
    let private: Vec<u16> = scratch.as_os_str().encode_wide().collect();
    if root.contains(&0) || private.contains(&0) {
        return Err("environment path contains NUL");
    }

    // Fixed ASCII keys are already in case-insensitive alphabetical order.
    let entries: [(&str, &[u16]); 6] = [
        ("APPDATA", &private),
        ("LOCALAPPDATA", &private),
        ("PATH", &[]),
        ("SystemRoot", &root),
        ("TEMP", &private),
        ("TMP", &private),
    ];
    let mut block = Vec::new();
    for (key, value) in entries {
        block.extend(key.encode_utf16());
        block.push(b'=' as u16);
        block.extend_from_slice(value);
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn block_has_only_explicit_sorted_variables_and_double_nul() {
        let block = build(Path::new(r"C:\Windows"), Path::new(r"C:\private test")).unwrap();
        assert!(block.ends_with(&[0, 0]));
        let entries: Vec<String> = block[..block.len() - 1]
            .split(|unit| *unit == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| String::from_utf16(entry).unwrap())
            .collect();
        assert_eq!(
            entries,
            [
                r"APPDATA=C:\private test",
                r"LOCALAPPDATA=C:\private test",
                "PATH=",
                r"SystemRoot=C:\Windows",
                r"TEMP=C:\private test",
                r"TMP=C:\private test"
            ]
        );
    }

    #[test]
    fn rejects_relative_paths_and_embedded_nul() {
        assert!(build(Path::new("Windows"), Path::new(r"C:\private")).is_err());
        assert!(build(Path::new(r"C:\Windows"), Path::new("private")).is_err());
        let invalid = OsString::from_wide(&[b'C' as u16, b':' as u16, b'\\' as u16, 0]);
        assert!(build(Path::new(&invalid), Path::new(r"C:\private")).is_err());
    }
}
