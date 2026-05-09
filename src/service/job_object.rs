//! RAII wrapper around a Windows Job Object configured with
//! `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` — when the last handle to the job
//! closes (e.g., the wsm wrapper process exits), every process assigned to
//! the job is terminated. Used by the wrapper to ensure descendant
//! processes don't outlive the service.

use std::io;
use std::mem;
use std::os::windows::io::AsRawHandle;

use anyhow::{Context, Result, anyhow};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

/// An owned handle to a Windows Job Object. When dropped, the underlying
/// kernel object is closed; with `KILL_ON_JOB_CLOSE`, that cascades a kill
/// to every assigned process.
pub struct JobObject {
    handle: HANDLE,
}

// HANDLE is `isize` in windows-sys; conceptually fine to send across threads
// because it's the kernel that owns the object, not us.
unsafe impl Send for JobObject {}
unsafe impl Sync for JobObject {}

impl JobObject {
    /// Create an unnamed Job Object with `KILL_ON_JOB_CLOSE` set.
    pub fn create_kill_on_close() -> Result<Self> {
        let handle = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
        if handle.is_null() {
            return Err(anyhow!(
                "CreateJobObjectW failed: {}",
                io::Error::last_os_error()
            ));
        }
        let job = JobObject { handle };

        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                std::ptr::addr_of!(info) as *const _,
                mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(anyhow!(
                "SetInformationJobObject failed: {}",
                io::Error::last_os_error()
            ));
        }
        Ok(job)
    }

    /// Assign a `std::process::Child` to this job. After this call, the
    /// child and any future descendants are killed when the job closes.
    pub fn assign(&self, child: &std::process::Child) -> Result<()> {
        let proc_handle = child.as_raw_handle() as HANDLE;
        let ok = unsafe { AssignProcessToJobObject(self.handle, proc_handle) };
        if ok == 0 {
            return Err(anyhow!(
                "AssignProcessToJobObject failed: {}",
                io::Error::last_os_error()
            ))
            .context("assigning child to Job Object");
        }
        Ok(())
    }
}

impl Drop for JobObject {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(test)]
#[path = "job_object_tests.rs"]
mod job_object_tests;
