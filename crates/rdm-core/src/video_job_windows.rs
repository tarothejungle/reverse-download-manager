//! Unnamed Windows job for a future isolated video process group.
//!
//! The initial process is assigned atomically at creation. Callers must serialize startup,
//! cancellation, and quiescence checks, and must never add new processes after
//! interpreting an empty job as final. Only trusted tools using CreateProcess
//! for descendants are supported; Windows does not include WMI-created children
//! automatically in the job.

use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    SetHandleInformation, ERROR_INSUFFICIENT_BUFFER, HANDLE, HANDLE_FLAG_INHERIT, WAIT_FAILED,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, IsProcessInJob, JobObjectBasicAccountingInformation,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, GetProcessId,
    InitializeProcThreadAttributeList, OpenProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    CREATE_UNICODE_ENVIRONMENT, CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

/// The only job handle must remain private and non-inheritable, so closing it
/// requests termination if the owner disappears. Close is not confirmation that
/// termination has completed and must not authorize staging inspection.
pub(crate) struct VideoJob {
    handle: OwnedHandle,
    launch_attempted: bool,
    fine_timer: bool,
}

impl Drop for VideoJob {
    fn drop(&mut self) {
        if self.fine_timer {
            // SAFETY: balance only successful requests for the same period.
            unsafe { windows_sys::Win32::Media::timeEndPeriod(1) };
        }
    }
}

/// Process owner for a single video transfer. Methods serialize startup,
/// cancellation, quiescence and publication through the same lock. This is not
/// wired to the queue; callers must supply trusted paths and private staging.
pub(crate) struct ManagedVideoJob {
    inner: std::sync::Mutex<ManagedVideoJobInner>,
}

struct ManagedVideoJobInner {
    job: VideoJob,
    lifecycle: crate::video_lifecycle::VideoLifecycle,
    leader: Option<OwnedHandle>,
    descendants: std::collections::HashMap<u32, OwnedHandle>,
    tracking_uncertain: bool,
    cleanup_started: bool,
}

impl ManagedVideoJob {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            inner: std::sync::Mutex::new(ManagedVideoJobInner {
                job: VideoJob::new()?,
                lifecycle: crate::video_lifecycle::VideoLifecycle::new(),
                leader: None,
                descendants: std::collections::HashMap::new(),
                tracking_uncertain: false,
                cleanup_started: false,
            }),
        })
    }

    pub(crate) fn start(
        &self,
        executable: &Path,
        args: &[&[u16]],
        system_root: &Path,
        scratch: &Path,
    ) -> io::Result<()> {
        self.start_inner(executable, args, system_root, scratch, false)
            .map(|_| ())
    }

    /// Start with stdout captured through a dedicated pipe. Stdin is closed and
    /// stderr is discarded. The reader must be drained while the child runs.
    pub(crate) fn start_with_stdout(
        &self,
        executable: &Path,
        args: &[&[u16]],
        system_root: &Path,
        scratch: &Path,
    ) -> io::Result<std::fs::File> {
        self.start_inner(executable, args, system_root, scratch, true)?
            .ok_or_else(|| io::Error::other("missing stdout pipe"))
    }

    fn start_inner(
        &self,
        executable: &Path,
        args: &[&[u16]],
        system_root: &Path,
        scratch: &Path,
        capture: bool,
    ) -> io::Result<Option<std::fs::File>> {
        use crate::video_lifecycle::Phase;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("video state uncertain"))?;
        if inner.lifecycle.phase() != Phase::Starting {
            return Err(io::Error::other("video cannot be started"));
        }
        match inner
            .job
            .launch_inner(executable, args, system_root, scratch, capture)
        {
            Ok((process, stdout)) => {
                inner.leader = Some(process);
                inner.lifecycle.attached().map_err(io::Error::other)?;
                Ok(stdout)
            }
            Err(error) => {
                inner.lifecycle.start_failed().map_err(io::Error::other)?;
                Err(error)
            }
        }
    }

    pub(crate) fn cancel(&self) -> io::Result<crate::video_lifecycle::Phase> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("video state uncertain"))?;
        if inner.lifecycle.cancel() == crate::video_lifecycle::Action::TerminateGroup {
            if inner.track_processes().is_err() {
                inner.tracking_uncertain = true;
            }
            inner.job.terminate()?;
        }
        Ok(inner.lifecycle.phase())
    }

    /// Nonblocking observation. Errors never count as process termination.
    pub(crate) fn poll(&self) -> io::Result<crate::video_lifecycle::Phase> {
        use crate::video_lifecycle::Phase;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("video state uncertain"))?;
        if inner.leader.is_some() && inner.track_processes().is_err() {
            inner.tracking_uncertain = true;
        }
        if inner.lifecycle.phase() == Phase::Running {
            let leader = inner
                .leader
                .as_ref()
                .ok_or_else(|| io::Error::other("missing process handle"))?;
            // SAFETY: leader remains owned while the lock is held.
            match unsafe { WaitForSingleObject(leader.as_raw_handle(), 0) } {
                WAIT_TIMEOUT => return Ok(Phase::Running),
                WAIT_OBJECT_0 => {
                    let mut exit_code = 0;
                    // SAFETY: process handle and output pointer are valid.
                    if unsafe { GetExitCodeProcess(leader.as_raw_handle(), &mut exit_code) } == 0 {
                        return Err(io::Error::last_os_error());
                    }
                    inner
                        .lifecycle
                        .leader_exited(exit_code == 0)
                        .map_err(io::Error::other)?;
                }
                WAIT_FAILED => return Err(io::Error::last_os_error()),
                _ => return Err(io::Error::other("unexpected process wait result")),
            }
        }
        if matches!(
            inner.lifecycle.phase(),
            Phase::Draining { .. } | Phase::Terminating
        ) {
            let accounting = inner.job.accounting()?;
            if accounting.ActiveProcesses == 0 {
                // A missed process, failed observation, or PID reuse makes the
                // lifetime count disagree with the handles we can actually wait on.
                if inner.tracking_uncertain
                    || accounting.TotalProcesses as usize != inner.descendants.len() + 1
                {
                    return Err(io::Error::other("video group termination not confirmed"));
                }
                for descendant in inner.descendants.values() {
                    // SAFETY: owned handles remain valid under the lock.
                    match unsafe { WaitForSingleObject(descendant.as_raw_handle(), 0) } {
                        WAIT_OBJECT_0 => {}
                        WAIT_TIMEOUT => return Ok(inner.lifecycle.phase()),
                        WAIT_FAILED => return Err(io::Error::last_os_error()),
                        _ => return Err(io::Error::other("unexpected process wait result")),
                    }
                }
                let leader = inner
                    .leader
                    .as_ref()
                    .ok_or_else(|| io::Error::other("missing process handle"))?;
                // SAFETY: the owned process handle remains valid under the lock.
                match unsafe { WaitForSingleObject(leader.as_raw_handle(), 0) } {
                    WAIT_OBJECT_0 => inner.lifecycle.group_empty().map_err(io::Error::other)?,
                    WAIT_TIMEOUT => {}
                    WAIT_FAILED => return Err(io::Error::last_os_error()),
                    _ => return Err(io::Error::other("unexpected process wait result")),
                }
            }
        }
        Ok(inner.lifecycle.phase())
    }

    /// The closure must publish without replacement and report success only
    /// after the filesystem operation succeeds. Panic poisons the shared lock.
    fn publish<T, E>(&self, publish: impl FnOnce() -> Result<T, E>) -> io::Result<Result<T, E>> {
        use crate::video_lifecycle::Phase;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("video state uncertain"))?;
        if inner.lifecycle.phase() != Phase::ReadyToPublish {
            return Err(io::Error::other("video is not ready to publish"));
        }
        match publish() {
            Ok(value) => {
                inner.lifecycle.published().map_err(io::Error::other)?;
                Ok(Ok(value))
            }
            Err(error) => Ok(Err(error)),
        }
    }

    /// Validate and publish a finished staged file while holding the same lock
    /// as cancellation. The owner must keep staging private and unchanged until
    /// this operation completes; the two directories must be on the same volume.
    pub(crate) fn publish_staged(
        &self,
        staging_directory: &Path,
        destination_directory: &Path,
        destination_name: &std::ffi::OsStr,
    ) -> io::Result<Result<std::path::PathBuf, String>> {
        self.publish(|| {
            let name = crate::video_output::completed_staged_name_after_success(staging_directory)?;
            crate::video_output::publish_no_replace(
                staging_directory,
                &name,
                destination_directory,
                destination_name,
            )
        })
    }

    /// Run an owner-supplied cleanup at most once, after a terminal lifecycle
    /// transition. The owner must independently prove path ownership and keep
    /// all scratch and staging paths private. An error or panic is not retryable.
    pub(crate) fn cleanup_once<T, E>(
        &self,
        cleanup: impl FnOnce() -> Result<T, E>,
    ) -> io::Result<Result<T, E>> {
        use crate::video_lifecycle::Phase;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("video state uncertain"))?;
        if !matches!(inner.lifecycle.phase(), Phase::Finished(_)) || inner.cleanup_started {
            return Err(io::Error::other("video cleanup not authorized"));
        }
        inner.cleanup_started = true;
        Ok(cleanup())
    }
}

impl ManagedVideoJobInner {
    fn track_processes(&mut self) -> io::Result<()> {
        #[repr(C)]
        struct ProcessIds {
            assigned: u32,
            listed: u32,
            ids: [usize; 256],
        }
        let Some(leader) = self.leader.as_ref() else {
            return Ok(());
        };
        // SAFETY: leader is a live owned handle.
        let leader_pid = unsafe { GetProcessId(leader.as_raw_handle()) };
        if leader_pid == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut list = ProcessIds {
            assigned: 0,
            listed: 0,
            ids: [0; 256],
        };
        // SAFETY: buffer has sufficient size and alignment for the fixed array.
        if unsafe {
            QueryInformationJobObject(
                self.job.handle.as_raw_handle(),
                JobObjectBasicProcessIdList,
                (&mut list as *mut ProcessIds).cast(),
                size_of::<ProcessIds>() as u32,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if list.assigned != list.listed || list.listed as usize > list.ids.len() {
            return Err(io::Error::other("incomplete video process list"));
        }
        for &id in &list.ids[..list.listed as usize] {
            let pid =
                u32::try_from(id).map_err(|_| io::Error::other("invalid video process id"))?;
            if pid == leader_pid || self.descendants.contains_key(&pid) {
                continue;
            }
            // SAFETY: successful OpenProcess returns a new owned handle.
            let raw = unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    0,
                    pid,
                )
            };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
            let mut belongs = 0;
            // SAFETY: handles and output pointer are valid.
            if unsafe {
                IsProcessInJob(
                    handle.as_raw_handle(),
                    self.job.handle.as_raw_handle(),
                    &mut belongs,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if belongs == 0 {
                return Err(io::Error::other("video process identity uncertain"));
            }
            self.descendants.insert(pid, handle);
        }
        Ok(())
    }
}

impl VideoJob {
    pub(crate) fn new() -> io::Result<Self> {
        // SAFETY: null security attributes create a non-inheritable handle;
        // null name creates a new unnamed job.
        let raw = unsafe { CreateJobObjectW(null(), null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: CreateJobObjectW returned a new handle owned by this function.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: this C structure consists of integers and zero is valid for
        // all fields. Only the kill-on-close limit is enabled; breakaway is not.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: handle is live and limits points to a correctly sized value.
        let ok = unsafe {
            SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            handle,
            launch_attempted: false,
            // Short runtime version checks can finish within one Windows timer tick.
            fine_timer: unsafe { windows_sys::Win32::Media::timeBeginPeriod(1) == 0 },
        })
    }

    /// Launch one trusted executable using an explicit environment and scratch
    /// directory. The owner must serialize this call with cancellation and must
    /// verify the executable and paths independently. This variant inherits no handles.
    /// No retries or new process admission are permitted after a launch attempt.
    pub(crate) fn launch(
        &mut self,
        executable: &Path,
        args: &[&[u16]],
        system_root: &Path,
        scratch: &Path,
    ) -> io::Result<OwnedHandle> {
        self.launch_inner(executable, args, system_root, scratch, false)
            .map(|(leader, _)| leader)
    }

    fn launch_inner(
        &mut self,
        executable: &Path,
        args: &[&[u16]],
        system_root: &Path,
        scratch: &Path,
        capture: bool,
    ) -> io::Result<(OwnedHandle, Option<std::fs::File>)> {
        if self.launch_attempted {
            return Err(io::Error::other("video job launch already attempted"));
        }
        // No later call may admit a process, including after validation fails.
        self.launch_attempted = true;
        if !executable.is_absolute()
            || !executable.is_file()
            || !scratch.is_dir()
            || !system_root.is_dir()
        {
            return Err(io::Error::other("invalid video process paths"));
        }
        let mut application: Vec<u16> = executable.as_os_str().encode_wide().collect();
        let mut command_line =
            crate::video_windows_command::encode(&application, args).map_err(io::Error::other)?;
        let mut environment = crate::video_windows_environment::build(system_root, scratch)
            .map_err(io::Error::other)?;
        let mut current_dir: Vec<u16> = scratch.as_os_str().encode_wide().collect();
        application.push(0);
        current_dir.push(0);
        let pipes = if capture {
            Some(ProbePipes::new()?)
        } else {
            None
        };
        let attributes =
            JobAttributes::with_handles(self, pipes.as_ref().map(ProbePipes::handles))?;
        // SAFETY: these output structures are valid zero-initialized.
        let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attributes.as_ptr();
        // A windowless console also keeps inherited child consoles invisible.
        startup.StartupInfo.dwFlags = STARTF_USESHOWWINDOW;
        startup.StartupInfo.wShowWindow = 0;
        if let Some(pipes) = &pipes {
            startup.StartupInfo.dwFlags |= STARTF_USESTDHANDLES;
            startup.StartupInfo.hStdInput = pipes.input.as_raw_handle();
            startup.StartupInfo.hStdOutput = pipes.output.as_raw_handle();
            startup.StartupInfo.hStdError = pipes.error.as_raw_handle();
        }
        let mut process: PROCESS_INFORMATION = unsafe { zeroed() };
        // SAFETY: strings and environment are NUL-terminated and live through
        // the call, and the attribute list contains the live job handle.
        let ok = unsafe {
            CreateProcessW(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                null(),
                null(),
                i32::from(capture),
                EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                environment.as_mut_ptr().cast(),
                current_dir.as_ptr(),
                &startup.StartupInfo,
                &mut process,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful CreateProcessW returns two owned handles.
        let thread = unsafe { OwnedHandle::from_raw_handle(process.hThread) };
        let leader = unsafe { OwnedHandle::from_raw_handle(process.hProcess) };
        drop(thread);
        Ok((leader, pipes.map(|pipes| std::fs::File::from(pipes.reader))))
    }

    /// Requests termination only. Callers must still verify an empty job.
    pub(crate) fn terminate(&self) -> io::Result<()> {
        // SAFETY: the owned handle is valid while self is borrowed.
        if unsafe { TerminateJobObject(self.handle.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// An empty snapshot is meaningful only after admission has been closed.
    /// Failure is never interpreted as an empty job.
    pub(crate) fn active_processes(&self) -> io::Result<u32> {
        Ok(self.accounting()?.ActiveProcesses)
    }

    fn accounting(&self) -> io::Result<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION> {
        // SAFETY: zero is valid for this integer-only C structure.
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
        // SAFETY: the output buffer is writable and correctly sized; the
        // optional return-length pointer may be null.
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(info)
    }
}

struct ProbePipes {
    reader: OwnedHandle,
    input: OwnedHandle,
    output: OwnedHandle,
    error: OwnedHandle,
}

impl ProbePipes {
    fn new() -> io::Result<Self> {
        fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
            let mut read = null_mut();
            let mut write = null_mut();
            let security = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: null_mut(),
                bInheritHandle: 1,
            };
            // SAFETY: valid outputs and security attributes; handles are owned on success.
            if unsafe { CreatePipe(&mut read, &mut write, &security, 0) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(unsafe {
                (
                    OwnedHandle::from_raw_handle(read),
                    OwnedHandle::from_raw_handle(write),
                )
            })
        }
        let (reader, output) = pipe()?;
        // SAFETY: reader is a valid owned pipe handle.
        if unsafe { SetHandleInformation(reader.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let (input, input_writer) = pipe()?;
        drop(input_writer);
        let error: OwnedHandle = std::fs::OpenOptions::new().write(true).open("NUL")?.into();
        // SAFETY: error is an owned handle for the null device.
        if unsafe {
            SetHandleInformation(
                error.as_raw_handle(),
                HANDLE_FLAG_INHERIT,
                HANDLE_FLAG_INHERIT,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            reader,
            input,
            output,
            error,
        })
    }

    fn handles(&self) -> [HANDLE; 3] {
        [
            self.input.as_raw_handle(),
            self.output.as_raw_handle(),
            self.error.as_raw_handle(),
        ]
    }
}

/// Owns an initialized attribute list and keeps both the job and the job-handle
/// array alive until Windows has finished using the list. No process is started.
struct JobAttributes<'a> {
    buffer: *mut u8,
    layout: Layout,
    _job_handle: Box<[HANDLE; 1]>,
    _inherited_handles: Option<Box<[HANDLE; 3]>>,
    _job: &'a VideoJob,
}

impl<'a> JobAttributes<'a> {
    fn new(job: &'a VideoJob) -> io::Result<Self> {
        Self::with_handles(job, None)
    }

    fn with_handles(job: &'a VideoJob, handles: Option<[HANDLE; 3]>) -> io::Result<Self> {
        let count = if handles.is_some() { 2 } else { 1 };
        let mut size = 0usize;
        // SAFETY: a null list requests the required size and is expected to fail.
        let result = unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
        if result != 0 {
            return Err(io::Error::other("invalid process attribute list size"));
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32) {
            return Err(error);
        }
        if size == 0 {
            return Err(io::Error::other("invalid process attribute list size"));
        }
        // Windows heap allocations provide at least 16-byte alignment on 64-bit
        // systems; use that alignment for the opaque attribute list as well.
        let layout = Layout::from_size_align(size, 16)
            .map_err(|_| io::Error::other("invalid process attribute allocation"))?;
        // SAFETY: layout is nonzero and valid. Allocation is released below or
        // by Drop after successful initialization.
        let buffer = unsafe { alloc_zeroed(layout) };
        if buffer.is_null() {
            return Err(io::Error::other("process attribute allocation failed"));
        }
        let mut supplied_size = size;
        // SAFETY: buffer is aligned and has the requested size.
        if unsafe { InitializeProcThreadAttributeList(buffer.cast(), count, 0, &mut supplied_size) }
            == 0
        {
            let error = io::Error::last_os_error();
            // SAFETY: initialization failed; no list needs destruction.
            unsafe { dealloc(buffer, layout) };
            return Err(error);
        }
        let value = Box::new([job.handle.as_raw_handle()]);
        let attributes = Self {
            buffer,
            layout,
            _job_handle: value,
            _inherited_handles: handles.map(Box::new),
            _job: job,
        };
        // SAFETY: the initialized list and stable boxed handle array outlive
        // the call and stay alive until the list is deleted in Drop.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                attributes.buffer.cast(),
                0,
                PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                attributes._job_handle.as_ptr().cast(),
                size_of::<HANDLE>(),
                null_mut(),
                null(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if let Some(handles) = &attributes._inherited_handles {
            // SAFETY: boxed handle array remains stable until attribute list destruction.
            if unsafe {
                UpdateProcThreadAttribute(
                    attributes.buffer.cast(),
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                    handles.as_ptr().cast(),
                    size_of::<[HANDLE; 3]>(),
                    null_mut(),
                    null(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(attributes)
    }

    fn as_ptr(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.cast()
    }
}

impl Drop for JobAttributes<'_> {
    fn drop(&mut self) {
        // SAFETY: initialization succeeded, and the list is deleted exactly
        // once before its backing allocation and boxed handle array are freed.
        unsafe {
            DeleteProcThreadAttributeList(self.as_ptr());
            dealloc(self.buffer, self.layout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows_sys::Win32::System::JobObjects::{
        IsProcessInJob, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, CREATE_NO_WINDOW, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    #[test]
    fn cleanup_requires_terminal_state_and_is_attempted_once() {
        use crate::video_lifecycle::{Outcome, Phase};
        let job = ManagedVideoJob::new().unwrap();
        assert!(job
            .cleanup_once(|| -> Result<(), ()> { panic!("starting cleanup") })
            .is_err());
        assert_eq!(job.cancel().unwrap(), Phase::Finished(Outcome::Cancelled));
        assert_eq!(
            job.cleanup_once(|| Err::<(), _>("failed")).unwrap(),
            Err("failed")
        );
        assert!(job
            .cleanup_once(|| -> Result<(), ()> { panic!("cleanup repeated") })
            .is_err());
    }

    // Fixture-only launcher. It inherits the Sandbox environment and does not
    // implement the argument/environment policy needed by real video tools.
    fn launch_fixture(job: &VideoJob, executable: &Path) -> io::Result<OwnedHandle> {
        launch_fixture_with_args(
            job,
            executable,
            &[&"leader".encode_utf16().collect::<Vec<_>>()],
        )
    }

    fn launch_fixture_with_args(
        job: &VideoJob,
        executable: &Path,
        args: &[&[u16]],
    ) -> io::Result<OwnedHandle> {
        launch_fixture_with_environment(job, executable, args, None)
    }

    fn launch_fixture_with_environment(
        job: &VideoJob,
        executable: &Path,
        args: &[&[u16]],
        mut environment: Option<&mut [u16]>,
    ) -> io::Result<OwnedHandle> {
        if !executable.is_absolute() || !executable.is_file() {
            return Err(io::Error::other("fixture executable unavailable"));
        }
        let mut application: Vec<u16> = executable.as_os_str().encode_wide().collect();
        let mut command_line =
            crate::video_windows_command::encode(&application, args).map_err(io::Error::other)?;
        application.push(0);
        let attributes = JobAttributes::new(job)?;
        // SAFETY: the Windows structures are initialized before use.
        let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attributes.as_ptr();
        // SAFETY: Windows fills this structure on success.
        let mut process: PROCESS_INFORMATION = unsafe { zeroed() };
        // SAFETY: application and writable command line are NUL-terminated;
        // startup and its attribute list stay alive through CreateProcessW.
        let environment_ptr = environment
            .as_mut()
            .map_or(null(), |block| block.as_mut_ptr().cast());
        let flags = EXTENDED_STARTUPINFO_PRESENT
            | CREATE_NO_WINDOW
            | if environment.is_some() {
                CREATE_UNICODE_ENVIRONMENT
            } else {
                0
            };
        let ok = unsafe {
            CreateProcessW(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                null(),
                null(),
                0,
                flags,
                environment_ptr,
                null(),
                &startup.StartupInfo,
                &mut process,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful CreateProcessW returns two newly owned handles.
        let thread = unsafe { OwnedHandle::from_raw_handle(process.hThread) };
        let child = unsafe { OwnedHandle::from_raw_handle(process.hProcess) };
        drop(thread);
        Ok(child)
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn explicit_environment_does_not_inherit_parent_variables() {
        let dir = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let output = dir.join("environment.txt");
        assert!(!output.exists());
        let role: Vec<u16> = "environment".encode_utf16().collect();
        let mut job = VideoJob::new().unwrap();
        let process = job
            .launch(&executable, &[&role], &system_root, &dir)
            .unwrap();
        // SAFETY: process is a live owned handle.
        assert_eq!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), 10000) },
            WAIT_OBJECT_0
        );
        assert!(job
            .launch(&executable, &[&role], &system_root, &dir)
            .is_err());
        let names = std::fs::read_to_string(output).unwrap();
        assert_eq!(
            names.lines().collect::<Vec<_>>(),
            [
                "APPDATA",
                "LOCALAPPDATA",
                "PATH",
                "SYSTEMROOT",
                "TEMP",
                "TMP"
            ]
        );
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn failed_validation_closes_process_admission() {
        let dir = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let mut job = VideoJob::new().unwrap();
        assert!(job
            .launch(Path::new("relative.exe"), &[], &system_root, &dir)
            .is_err());
        assert!(job.launch(&executable, &[], &system_root, &dir).is_err());
        assert_eq!(job.active_processes().unwrap(), 0);
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn isolated_launcher_assigns_leader_and_descendants_before_execution() {
        let dir = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let role: Vec<u16> = "isolated-leader".encode_utf16().collect();
        let mut job = VideoJob::new().unwrap();
        let leader = job
            .launch(&executable, &[&role], &system_root, &dir)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !dir.join("isolated-ready").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid: u32 = std::fs::read_to_string(dir.join("isolated-ready"))
            .expect("isolated child did not start")
            .parse()
            .unwrap();
        // SAFETY: OpenProcess returns an owned handle on success.
        let raw = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        assert!(!raw.is_null());
        // SAFETY: raw is a newly owned process handle.
        let child = unsafe { OwnedHandle::from_raw_handle(raw) };
        for process in [&leader, &child] {
            let mut belongs = 0;
            // SAFETY: both handles are live and belongs is writable.
            assert_ne!(
                unsafe {
                    IsProcessInJob(
                        process.as_raw_handle(),
                        job.handle.as_raw_handle(),
                        &mut belongs,
                    )
                },
                0
            );
            assert_ne!(belongs, 0);
        }
        job.terminate().unwrap();
        for process in [&leader, &child] {
            // SAFETY: the owned process handle remains live while waiting.
            assert_eq!(
                unsafe { WaitForSingleObject(process.as_raw_handle(), 10000) },
                WAIT_OBJECT_0
            );
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.active_processes().unwrap() != 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.active_processes().unwrap(), 0);
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn managed_job_cancellation_stops_descendant_and_disallows_publication() {
        use crate::video_lifecycle::{Outcome, Phase};
        let dir = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let role: Vec<u16> = "isolated-leader".encode_utf16().collect();
        let job = ManagedVideoJob::new().unwrap();
        job.start(&executable, &[&role], &system_root, &dir)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !dir.join("isolated-ready").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid: u32 = std::fs::read_to_string(dir.join("isolated-ready"))
            .unwrap()
            .parse()
            .unwrap();
        // SAFETY: OpenProcess returns an owned process handle on success.
        let raw = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        assert!(!raw.is_null());
        // SAFETY: raw is a newly owned process handle.
        let child = unsafe { OwnedHandle::from_raw_handle(raw) };
        assert_eq!(job.cancel().unwrap(), Phase::Terminating);
        // SAFETY: child handle remains valid while waiting.
        assert_eq!(
            unsafe { WaitForSingleObject(child.as_raw_handle(), 10000) },
            WAIT_OBJECT_0
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.poll().unwrap() != Phase::Finished(Outcome::Cancelled)
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.poll().unwrap(), Phase::Finished(Outcome::Cancelled));
        assert!(job
            .publish(|| -> Result<(), ()> { panic!("cancelled publication ran") })
            .is_err());
        assert!(job
            .start(&executable, &[&role], &system_root, &dir)
            .is_err());
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn concurrent_start_and_cancel_never_leaves_a_live_job() {
        use crate::video_lifecycle::{Outcome, Phase};
        use std::sync::{Arc, Barrier};

        let base = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        for iteration in 0..16 {
            let scratch = base.join(iteration.to_string());
            std::fs::create_dir(&scratch).unwrap();
            let job = Arc::new(ManagedVideoJob::new().unwrap());
            let barrier = Arc::new(Barrier::new(3));
            let starter = {
                let (job, barrier) = (job.clone(), barrier.clone());
                let (executable, system_root) = (executable.clone(), system_root.clone());
                std::thread::spawn(move || {
                    let role: Vec<u16> = "isolated-leader".encode_utf16().collect();
                    barrier.wait();
                    job.start(&executable, &[&role], &system_root, &scratch)
                })
            };
            let canceller = {
                let (job, barrier) = (job.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    job.cancel()
                })
            };
            barrier.wait();
            let started = starter.join().unwrap();
            let cancelled = canceller.join().unwrap().unwrap();
            assert!(matches!(
                cancelled,
                Phase::Terminating | Phase::Finished(Outcome::Cancelled)
            ));
            if started.is_err() {
                assert_eq!(cancelled, Phase::Finished(Outcome::Cancelled));
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while job.poll().unwrap() != Phase::Finished(Outcome::Cancelled)
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(job.poll().unwrap(), Phase::Finished(Outcome::Cancelled));
            assert_eq!(job.inner.lock().unwrap().job.active_processes().unwrap(), 0);
            assert!(job
                .publish(|| -> Result<(), ()> { panic!("cancelled publication ran") })
                .is_err());
        }
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn captured_job_contains_and_terminates_descendant() {
        use crate::video_lifecycle::{Outcome, Phase};
        let dir = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedVideoJob::new().unwrap();
        let role: Vec<u16> = "isolated-leader".encode_utf16().collect();
        let _stdout = job
            .start_with_stdout(&executable, &[&role], &system_root, &dir)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !dir.join("isolated-ready").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let pid: u32 = std::fs::read_to_string(dir.join("isolated-ready"))
            .unwrap()
            .parse()
            .unwrap();
        // SAFETY: OpenProcess returns a newly owned handle on success.
        let raw = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        assert!(!raw.is_null());
        let child = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut belongs = 0;
        {
            let inner = job.inner.lock().unwrap();
            // SAFETY: handles are valid and belongs is writable.
            assert_ne!(
                unsafe {
                    IsProcessInJob(
                        child.as_raw_handle(),
                        inner.job.handle.as_raw_handle(),
                        &mut belongs,
                    )
                },
                0
            );
            assert_ne!(belongs, 0, "captured child not in job");
            assert!(inner.job.active_processes().unwrap() >= 2);
        }
        assert_eq!(job.cancel().unwrap(), Phase::Terminating);
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.poll().unwrap() != Phase::Finished(Outcome::Cancelled)
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.poll().unwrap(), Phase::Finished(Outcome::Cancelled));
        // SAFETY: child is a valid owned process handle.
        let immediate = unsafe { WaitForSingleObject(child.as_raw_handle(), 0) };
        let observed_at = Instant::now();
        // The diagnostic wait does not change the immediate completion assertion.
        let eventual = unsafe { WaitForSingleObject(child.as_raw_handle(), 10000) };
        eprintln!(
            "child wait: immediate={immediate}, eventual={eventual}, elapsed={:?}",
            observed_at.elapsed()
        );
        assert_eq!(immediate, WAIT_OBJECT_0, "job empty but child not signaled");
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn uncertain_tracking_never_authorizes_publication() {
        let scratch = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedVideoJob::new().unwrap();
        let role: Vec<u16> = "isolated-leader".encode_utf16().collect();
        let _stdout = job
            .start_with_stdout(&executable, &[&role], &system_root, &scratch)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !scratch.join("isolated-ready").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(scratch.join("isolated-ready").exists());
        // Simulate a failed observation; later successful observations must not clear it.
        job.inner.lock().unwrap().tracking_uncertain = true;
        job.cancel().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match job.poll() {
                Err(error) => {
                    assert_eq!(error.to_string(), "video group termination not confirmed");
                    break;
                }
                Ok(crate::video_lifecycle::Phase::ReadyToPublish) => {
                    panic!("unconfirmed job authorized publication")
                }
                Ok(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                other => panic!("unexpected job state: {other:?}"),
            }
        }
        assert!(job
            .publish(|| -> Result<(), ()> { panic!("publication ran") })
            .is_err());
        assert!(job
            .cleanup_once(|| -> Result<(), ()> { panic!("uncertain cleanup ran") })
            .is_err());
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn unobserved_descendant_does_not_authorize_publication() {
        let scratch = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedVideoJob::new().unwrap();
        let role: Vec<u16> = "successful-family".encode_utf16().collect();
        let _stdout = job
            .start_with_stdout(&executable, &[&role], &system_root, &scratch)
            .unwrap();
        {
            let inner = job.inner.lock().unwrap();
            // Wait for the complete short-lived family without observing its child.
            assert_eq!(
                unsafe {
                    WaitForSingleObject(inner.leader.as_ref().unwrap().as_raw_handle(), 10000)
                },
                WAIT_OBJECT_0
            );
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match job.poll() {
                Err(error) => {
                    assert_eq!(error.to_string(), "video group termination not confirmed");
                    break;
                }
                Ok(crate::video_lifecycle::Phase::ReadyToPublish) => {
                    panic!("unconfirmed descendant authorized publication")
                }
                Ok(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                other => panic!("unexpected job state: {other:?}"),
            }
        }
        assert!(job
            .publish(|| -> Result<(), ()> { panic!("publication ran") })
            .is_err());
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn observed_successful_descendant_allows_publication_after_signal() {
        use crate::video_lifecycle::Phase;
        let scratch = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedVideoJob::new().unwrap();
        let role: Vec<u16> = "gated-family".encode_utf16().collect();
        let _stdout = job
            .start_with_stdout(&executable, &[&role], &system_root, &scratch)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !scratch.join("gated-child-ready").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(scratch.join("gated-child-ready").exists());
        let child_pid: u32 = std::fs::read_to_string(scratch.join("gated-child-ready"))
            .unwrap()
            .parse()
            .unwrap();
        assert_ne!(job.poll().unwrap(), Phase::ReadyToPublish);
        assert!(job
            .inner
            .lock()
            .unwrap()
            .descendants
            .contains_key(&child_pid));
        assert!(job
            .publish(|| -> Result<(), ()> { panic!("live child publication") })
            .is_err());
        std::fs::write(scratch.join("gated-release"), b"release").unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match job.poll().unwrap() {
                Phase::ReadyToPublish => break,
                _ if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                phase => panic!("unexpected job state: {phase:?}"),
            }
        }
        {
            let inner = job.inner.lock().unwrap();
            for child in inner.descendants.values() {
                assert_eq!(
                    unsafe { WaitForSingleObject(child.as_raw_handle(), 0) },
                    WAIT_OBJECT_0
                );
            }
        }
        assert_eq!(job.publish(|| Ok::<_, ()>(())).unwrap(), Ok(()));
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn multiple_generations_are_observed_and_cancelled_before_completion() {
        use crate::video_lifecycle::{Outcome, Phase};
        let scratch = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedVideoJob::new().unwrap();
        let role: Vec<u16> = "family-leader".encode_utf16().collect();
        let _stdout = job
            .start_with_stdout(&executable, &[&role], &system_root, &scratch)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while (!scratch.join("family-child-ready").exists()
            || !scratch.join("family-grandchild-ready").exists())
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        let pids: Vec<u32> = ["family-child-ready", "family-grandchild-ready"]
            .iter()
            .map(|name| {
                std::fs::read_to_string(scratch.join(name))
                    .unwrap()
                    .parse()
                    .unwrap()
            })
            .collect();
        assert_eq!(job.poll().unwrap(), Phase::Running);
        assert!(job
            .cleanup_once(|| -> Result<(), ()> { panic!("live family cleanup") })
            .is_err());
        {
            let inner = job.inner.lock().unwrap();
            for pid in pids {
                assert!(inner.descendants.contains_key(&pid));
            }
        }
        assert!(job
            .publish(|| -> Result<(), ()> { panic!("live family publication") })
            .is_err());
        assert_eq!(job.cancel().unwrap(), Phase::Terminating);
        assert!(job
            .cleanup_once(|| -> Result<(), ()> { panic!("terminating family cleanup") })
            .is_err());
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.poll().unwrap() != Phase::Finished(Outcome::Cancelled)
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.poll().unwrap(), Phase::Finished(Outcome::Cancelled));
        let inner = job.inner.lock().unwrap();
        for handle in inner.descendants.values() {
            assert_eq!(
                unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) },
                WAIT_OBJECT_0
            );
        }
        drop(inner);
        assert_eq!(job.cleanup_once(|| Ok::<_, ()>(())).unwrap(), Ok(()));
        assert!(job
            .cleanup_once(|| -> Result<(), ()> { panic!("cleanup repeated") })
            .is_err());
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn managed_job_captures_stdout_with_closed_stdin() {
        use std::io::Read;
        let scratch = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedVideoJob::new().unwrap();
        let role: Vec<u16> = "capture".encode_utf16().collect();
        let mut stdout = job
            .start_with_stdout(&executable, &[&role], &system_root, &scratch)
            .unwrap();
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"captured fixture output");
        {
            let inner = job.inner.lock().unwrap();
            let accounting = inner.job.accounting().unwrap();
            eprintln!(
                "single fixture accounting: total={}, active={}",
                accounting.TotalProcesses, accounting.ActiveProcesses
            );
            #[repr(C)]
            struct ProcessIds {
                assigned: u32,
                listed: u32,
                ids: [usize; 64],
            }
            let mut ids = ProcessIds {
                assigned: 0,
                listed: 0,
                ids: [0; 64],
            };
            // SAFETY: buffer has the layout and size required for 64 process IDs.
            let ok = unsafe {
                QueryInformationJobObject(
                    inner.job.handle.as_raw_handle(),
                    windows_sys::Win32::System::JobObjects::JobObjectBasicProcessIdList,
                    (&mut ids as *mut ProcessIds).cast(),
                    size_of::<ProcessIds>() as u32,
                    null_mut(),
                )
            };
            assert_ne!(ok, 0);
            assert!(ids.listed <= 64);
            eprintln!(
                "job process list: assigned={}, listed={}, ids={:?}",
                ids.assigned,
                ids.listed,
                &ids.ids[..ids.listed as usize]
            );
            for &pid in &ids.ids[..ids.listed as usize] {
                // SAFETY: OpenProcess returns a newly owned handle on success.
                let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32) };
                if raw.is_null() {
                    eprintln!("process {pid}: unavailable");
                    continue;
                }
                let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
                let mut image = vec![0u16; 32768];
                let mut len = image.len() as u32;
                // SAFETY: handle is valid and image and len are writable.
                let ok = unsafe {
                    windows_sys::Win32::System::Threading::QueryFullProcessImageNameW(
                        handle.as_raw_handle(),
                        0,
                        image.as_mut_ptr(),
                        &mut len,
                    )
                };
                if ok != 0 {
                    eprintln!(
                        "process {pid}: {}",
                        String::from_utf16_lossy(&image[..len as usize])
                    );
                }
            }
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.poll().unwrap() != crate::video_lifecycle::Phase::ReadyToPublish
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            job.poll().unwrap(),
            crate::video_lifecycle::Phase::ReadyToPublish
        );
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn managed_job_success_requires_publication() {
        use crate::video_lifecycle::{Outcome, Phase};
        let dir = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let role: Vec<u16> = "environment".encode_utf16().collect();
        let job = ManagedVideoJob::new().unwrap();
        job.start(&executable, &[&role], &system_root, &dir)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.poll().unwrap() != Phase::ReadyToPublish && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.poll().unwrap(), Phase::ReadyToPublish);
        assert_eq!(
            job.publish(|| Err::<(), _>("conflict")).unwrap(),
            Err("conflict")
        );
        assert_eq!(job.poll().unwrap(), Phase::ReadyToPublish);
        assert_eq!(job.publish(|| Ok::<_, ()>(())).unwrap(), Ok(()));
        assert_eq!(job.cancel().unwrap(), Phase::Finished(Outcome::Succeeded));
    }

    #[test]
    fn managed_job_cancel_before_start_blocks_launch() {
        use crate::video_lifecycle::{Outcome, Phase};
        let job = ManagedVideoJob::new().unwrap();
        assert_eq!(job.cancel().unwrap(), Phase::Finished(Outcome::Cancelled));
        assert!(job
            .start(
                Path::new("relative.exe"),
                &[],
                Path::new("relative"),
                Path::new("relative")
            )
            .is_err());
        assert_eq!(job.poll().unwrap(), Phase::Finished(Outcome::Cancelled));
        assert!(job
            .publish(|| -> Result<(), ()> { panic!("cancelled publication ran") })
            .is_err());
    }

    #[test]
    fn managed_job_failed_start_is_terminal() {
        use crate::video_lifecycle::{Outcome, Phase};
        let job = ManagedVideoJob::new().unwrap();
        assert!(job
            .start(
                Path::new("relative.exe"),
                &[],
                Path::new("relative"),
                Path::new("relative")
            )
            .is_err());
        assert_eq!(job.poll().unwrap(), Phase::Finished(Outcome::Failed));
        assert_eq!(job.cancel().unwrap(), Phase::Finished(Outcome::Failed));
        assert!(job
            .start(
                Path::new("relative.exe"),
                &[],
                Path::new("relative"),
                Path::new("relative")
            )
            .is_err());
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn encoded_arguments_round_trip_through_fixture() {
        let dir = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        let output = dir.join("arguments.bin");
        assert!(dir.is_absolute() && dir.is_dir());
        assert!(!output.exists());
        let mut cases: Vec<Vec<u16>> =
            ["", "a b", "tabs\tinside", "a\"b", "x\\", "a\\\"b", "雪 😀"]
                .into_iter()
                .map(|s| s.encode_utf16().collect())
                .collect();
        cases.push(vec![0xd800, b'x' as u16, 0xdc00]);
        let role: Vec<u16> = "arguments".encode_utf16().collect();
        let arguments: Vec<&[u16]> = std::iter::once(role.as_slice())
            .chain(cases.iter().map(Vec::as_slice))
            .collect();
        let job = VideoJob::new().unwrap();
        let process = launch_fixture_with_args(&job, &executable, &arguments).unwrap();
        // SAFETY: process is a live owned handle.
        assert_eq!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), 10000) },
            WAIT_OBJECT_0
        );
        let mut expected = Vec::new();
        for case in cases {
            expected.extend_from_slice(&(case.len() as u32).to_le_bytes());
            for unit in case {
                expected.extend_from_slice(&unit.to_le_bytes());
            }
        }
        assert_eq!(std::fs::read(output).unwrap(), expected);
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.active_processes().unwrap() != 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.active_processes().unwrap(), 0);
    }

    // Run only in Windows Sandbox. This does not launch any child process.
    #[test]
    #[ignore = "run only in an isolated Windows Sandbox"]
    fn new_job_is_empty_noninheritable_and_prevents_breakaway() {
        let job = VideoJob::new().unwrap();
        assert_eq!(job.active_processes().unwrap(), 0);
        let mut flags = 0;
        // SAFETY: the handle is live and flags is writable.
        assert_ne!(
            unsafe { GetHandleInformation(job.handle.as_raw_handle(), &mut flags) },
            0
        );
        assert_eq!(flags & HANDLE_FLAG_INHERIT, 0);

        // SAFETY: this structure is valid when zero-initialized.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        // SAFETY: handle and correctly sized output buffer are valid.
        let ok = unsafe {
            QueryInformationJobObject(
                job.handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                null_mut(),
            )
        };
        assert_ne!(ok, 0);
        let flags = limits.BasicLimitInformation.LimitFlags;
        assert_ne!(flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, 0);
        assert_eq!(
            flags & (JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK),
            0
        );
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox"]
    fn attribute_list_can_reference_an_owned_empty_job() {
        let job = VideoJob::new().unwrap();
        let attributes = JobAttributes::new(&job).unwrap();
        assert!(!attributes.as_ptr().is_null());
        assert_eq!(job.active_processes().unwrap(), 0);
        drop(attributes);
        assert_eq!(job.active_processes().unwrap(), 0);
    }

    #[test]
    #[ignore = "run only in an isolated Windows Sandbox with fixture variables"]
    fn fixture_leader_exits_before_descendants_and_termination_waits_for_empty_job() {
        let dir = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let executable = std::path::PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_EXE").unwrap());
        assert!(dir.is_absolute() && dir.is_dir());
        assert!(!dir.join("child-ready").exists());
        assert!(!dir.join("grandchild-ready").exists());
        assert!(!dir.join("leader-exit").exists());
        let job = VideoJob::new().unwrap();
        let leader = launch_fixture(&job, &executable).unwrap();
        let mut belongs = 0;
        // SAFETY: both handles are live and belongs is writable.
        assert_ne!(
            unsafe {
                IsProcessInJob(
                    leader.as_raw_handle(),
                    job.handle.as_raw_handle(),
                    &mut belongs,
                )
            },
            0
        );
        assert_ne!(belongs, 0);
        std::fs::write(dir.join("leader-exit"), b"exit").unwrap();
        // SAFETY: leader remains open while waiting.
        assert_eq!(
            unsafe { WaitForSingleObject(leader.as_raw_handle(), 10000) },
            WAIT_OBJECT_0
        );
        let deadline = Instant::now() + Duration::from_secs(10);
        while (!dir.join("child-ready").exists() || !dir.join("grandchild-ready").exists())
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        let descendants: Vec<_> = ["child", "grandchild"]
            .into_iter()
            .map(|name| {
                let pid: u32 = std::fs::read_to_string(dir.join(format!("{name}-ready")))
                    .expect("fixture descendant did not start")
                    .parse()
                    .unwrap();
                // SAFETY: opening this fixture PID does not transfer ownership.
                let raw = unsafe {
                    OpenProcess(
                        PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                        0,
                        pid,
                    )
                };
                assert!(!raw.is_null(), "fixture {name} cannot be opened");
                // SAFETY: OpenProcess returned a new owned handle.
                let process = unsafe { OwnedHandle::from_raw_handle(raw) };
                let mut in_job = 0;
                // SAFETY: both handles are live and in_job is writable.
                assert_ne!(
                    unsafe {
                        IsProcessInJob(
                            process.as_raw_handle(),
                            job.handle.as_raw_handle(),
                            &mut in_job,
                        )
                    },
                    0
                );
                assert_ne!(in_job, 0, "fixture {name} escaped job");
                process
            })
            .collect();
        assert!(job.active_processes().unwrap() >= 2);
        job.terminate().unwrap();
        for process in descendants {
            // SAFETY: the handle remains live and identifies the original process.
            assert_eq!(
                unsafe { WaitForSingleObject(process.as_raw_handle(), 10000) },
                WAIT_OBJECT_0
            );
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.active_processes().unwrap() != 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.active_processes().unwrap(), 0);
    }
}
