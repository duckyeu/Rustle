//! Starts Soloist so that it can never outlive Rustle.

use std::ffi::OsString;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Ends the process when dropped. Windows does the same if Rustle itself is killed.
pub struct Running {
    job: OwnedHandle,
}

impl Running {
    pub fn start(program: &Path, arguments: &[OsString]) -> io::Result<(Self, Child)> {
        let job = job()?;
        let mut child = hidden(program).args(arguments).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        // SAFETY: both handles are open and stay so during the call.
        let joined = unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle())) };
        if let Err(error) = joined {
            let _ = child.kill();
            return Err(error.into());
        }
        Ok((Self { job }, child))
    }

    /// Ends the process now, while its exit is still reported as usual.
    pub fn end(&self) {
        // SAFETY: the handle is open as long as `self` exists.
        let _ = unsafe { TerminateJobObject(HANDLE(self.job.as_raw_handle()), 0) };
    }
}

/// A program without a console window and without input.
pub fn hidden(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
    command
}

fn job() -> io::Result<OwnedHandle> {
    // SAFETY: a new handle that nothing else owns.
    let job = unsafe { OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the pointer and size describe `limits`, which outlives the call.
    unsafe {
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )?;
    }
    Ok(job)
}
