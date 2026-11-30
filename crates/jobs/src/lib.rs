// SPDX-License-Identifier: Apache-2.0

//! Async jobs, stored in CloudStack's `async_job` table so that `queryAsyncJobResult`, the UI
//! and a Java management server all see the same jobs.
//!
//! An async API call creates a job and returns its `jobid`. The job runs an orchestration
//! plan whose steps are persisted, so a peer can resume or clean up after a crash.

/// Job status. The discriminant is the value stored in `async_job.job_status` and returned
/// as `jobstatus`, as in CloudStack's `JobInfo.Status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum JobStatus {
    /// Still running.
    InProgress = 0,
    /// Finished successfully.
    Succeeded = 1,
    /// Finished with an error.
    Failed = 2,
    /// Cancelled before it finished.
    Cancelled = 3,
}

impl JobStatus {
    /// Whether the job has finished.
    pub const fn is_done(self) -> bool {
        !matches!(self, Self::InProgress)
    }
}
