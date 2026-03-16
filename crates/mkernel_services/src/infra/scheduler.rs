use mkernel_domain::error::KernelError;
use mkernel_domain::scheduling::{CoreId, PreemptionAction, SchedulingPolicy, TimeSlice};
use mkernel_domain::thread::ThreadId;

/// Controls thread scheduling across CPU cores.
///
/// Each core maintains its own scheduling queue. This trait provides
/// per-core operations and does **not** depend on `ThreadManager` —
/// the services layer is responsible for coordinating between the two.
pub trait Scheduler {
    /// Add a thread to the scheduling queue for the specified core.
    fn enqueue(&mut self, core_id: CoreId, thread_id: ThreadId) -> Result<(), KernelError>;

    /// Remove and return the next thread to run on the specified core,
    /// according to the active scheduling policy.
    fn dequeue_next(&mut self, core_id: CoreId) -> Result<Option<ThreadId>, KernelError>;

    /// Notify the scheduler that a timer tick has occurred on the given core.
    ///
    /// Returns a `PreemptionAction` indicating whether the current thread
    /// should continue, the core should switch to another thread, or the
    /// core should go idle.
    fn tick(&mut self, core_id: CoreId) -> Result<PreemptionAction, KernelError>;

    /// Set the scheduling policy for a specific core.
    fn set_policy(
        &mut self,
        core_id: CoreId,
        policy: SchedulingPolicy,
    ) -> Result<(), KernelError>;

    /// Set the default time slice for a specific core.
    fn set_time_slice(
        &mut self,
        core_id: CoreId,
        time_slice: TimeSlice,
    ) -> Result<(), KernelError>;

    /// Return the identifier of the thread currently running on a core,
    /// or `None` if the core is idle.
    fn get_current_thread(&self, core_id: CoreId) -> Result<Option<ThreadId>, KernelError>;

    /// Remove a thread from whatever scheduling queue it is in.
    fn remove(&mut self, thread_id: ThreadId) -> Result<(), KernelError>;

    /// Migrate a thread from one core's run queue to another.
    ///
    /// Used for cross-core load balancing. The thread must currently be
    /// enqueued on `from_core`.
    fn migrate(
        &mut self,
        thread_id: ThreadId,
        from_core: CoreId,
        to_core: CoreId,
    ) -> Result<(), KernelError>;
}
