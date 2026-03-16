use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::ContextFrame;
use mkernel_domain::resource::DomainId;
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{ThreadId, ThreadPriority};

/// Orchestrates the full lifecycle of a thread across multiple subsystems.
///
/// Composes `ThreadManager`, `ResourceDomainManager`, `ContextSwitch`, and
/// `Scheduler` to provide atomic high-level operations. Implementations
/// coordinate the correct ordering of calls across these subsystems so
/// callers don't need to know the sequence.
///
/// This trait is mutually exclusive with other orchestration traits —
/// it does **not** import or depend on any sibling in `services::*`.
pub trait ThreadLifecycle {
    /// Create a fully runnable thread in one atomic operation.
    ///
    /// Sequence: create thread → assign to domain → initialise CPU
    /// context → enqueue on the target core's scheduler.
    ///
    /// Returns the new thread's identifier and its initial context frame.
    fn spawn_thread(
        &mut self,
        domain_id: DomainId,
        priority: ThreadPriority,
        entry_point: usize,
        stack_pointer: usize,
        target_core: CoreId,
    ) -> Result<(ThreadId, ContextFrame), KernelError>;

    /// Fully tear down a thread.
    ///
    /// Sequence: remove from scheduler → remove from resource domain →
    /// terminate thread.
    fn kill_thread(&mut self, thread_id: ThreadId) -> Result<(), KernelError>;

    /// Current thread voluntarily yields its remaining time slice.
    ///
    /// The scheduler selects the next thread for the given core. If no
    /// other thread is runnable, the yielding thread continues.
    fn yield_thread(&mut self, core_id: CoreId) -> Result<(), KernelError>;
}
