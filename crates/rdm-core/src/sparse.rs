//! Sparse file allocation on Windows : set the sparse attribute on an already-open
//! file, then set_len to the known size.
//!
//! Non-Windows: `ftruncate` extends the file with zeros; on Linux an
//! unwritten tail of a truncated file occupies no blocks, which is the
//! practical equivalent. Windows builds without the `windows` feature skip
//! the sparse attribute and retain normal file allocation.

use std::fs::File;
use std::io;

#[cfg(all(windows, feature = "windows"))]
pub fn set_sparse(file: &File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::DeviceIoControl;

    /// `CTL_CODE(FILE_DEVICE_FILE_SYSTEM=0x0009, 20, METHOD_BUFFERED, FILE_ANY_ACCESS)`
    const FSCTL_SET_SPARSE: u32 = 0x0009_0050;

    let mut returned: u32 = 0;
    // SAFETY: valid handle from a real file; no buffers are passed and the
    // out parameter stays valid for the duration of the call.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle() as _,
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(all(windows, feature = "windows")))]
pub fn set_sparse(_file: &File) -> io::Result<()> {
    Ok(())
}

/// Pre-allocates `size` bytes on `file` if sparse allocation is enabled.
pub fn allocate(file: &File, size: u64, sparse: bool) -> io::Result<()> {
    if sparse {
        // Best effort: a filesystem/volume that rejects sparse files still
        // allocates normally below.
        let _ = set_sparse(file);
    }
    file.set_len(size)
}
