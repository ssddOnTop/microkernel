use mkernel_domain::error::KernelError;
use mkernel_domain::resource::DomainId;
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{BlockedReason, Thread, ThreadId, ThreadPriority, ThreadState};

/// Manages the lifecycle and state of threads within the microkernel.
///
/// Each method operates on a single thread identified by `ThreadId`.
/// This trait does **not** interact with the scheduler — thread
/// scheduling is handled separately through the `Scheduler` trait.
/// The services layer composes these two together.
pub trait ThreadManager {
    /// Create a new thread within the specified resource domain.
    ///
    /// The thread starts in the `Ready` state with the given priority.
    /// Returns the identifier of the newly created thread.
    fn create_thread(
        &mut self,
        domain_id: DomainId,
        priority: ThreadPriority,
        entry_point: usize,
        stack_pointer: usize,
    ) -> Result<ThreadId, KernelError>;

    /// Permanently terminate a thread and release its resources.
    fn terminate_thread(&mut self, thread_id: ThreadId) -> Result<(), KernelError>;

    /// Query the current state of a thread.
    fn get_thread_state(&self, thread_id: ThreadId) -> Result<ThreadState, KernelError>;

    /// Retrieve the full thread descriptor.
    fn get_thread(&self, thread_id: ThreadId) -> Result<Thread, KernelError>;

    /// Update a thread's scheduling priority.
    fn set_thread_priority(
        &mut self,
        thread_id: ThreadId,
        priority: ThreadPriority,
    ) -> Result<(), KernelError>;

    /// Suspend a thread, preventing it from being scheduled.
    fn suspend_thread(&mut self, thread_id: ThreadId) -> Result<(), KernelError>;

    /// Resume a previously suspended thread, making it eligible for scheduling.
    fn resume_thread(&mut self, thread_id: ThreadId) -> Result<(), KernelError>;

    /// Set the core affinity for a thread.
    fn set_core_affinity(
        &mut self,
        thread_id: ThreadId,
        core_id: Option<CoreId>,
    ) -> Result<(), KernelError>;

    /// Record *why* a thread is blocked, or clear the reason.
    ///
    /// Called by the orchestration layer when transitioning a thread
    /// to/from the `Blocked` state. Pass `None` to clear the reason
    /// when the thread is resumed.
    fn set_blocked_reason(
        &mut self,
        thread_id: ThreadId,
        reason: Option<BlockedReason>,
    ) -> Result<(), KernelError>;
}
