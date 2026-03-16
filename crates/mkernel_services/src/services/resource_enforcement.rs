use mkernel_domain::error::KernelError;
use mkernel_domain::resource::{BudgetStatus, DomainId};
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::ThreadId;

/// Orchestrates CPU budget accounting and domain throttling.
///
/// Composes `ResourceDomainManager` and `Scheduler` to enforce
/// per-domain CPU quotas. On each tick the preemption handler calls
/// `account_tick` to record time; when a domain exceeds its budget
/// its threads are removed from scheduling queues until the next
/// period.
///
/// This trait is mutually exclusive with other orchestration traits.
pub trait ResourceEnforcement {
    /// Account a scheduling tick's CPU time to the running thread's domain.
    ///
    /// Records `delta_us` of CPU time against the domain that owns
    /// `current_thread`, then checks whether the domain's budget is
    /// exceeded.
    fn account_tick(
        &mut self,
        core_id: CoreId,
        current_thread: ThreadId,
        delta_us: u64,
    ) -> Result<BudgetStatus, KernelError>;

    /// Throttle an over-budget domain by removing its threads from
    /// all scheduling queues.
    fn throttle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError>;

    /// Unthrottle a domain at the start of a new scheduling period.
    ///
    /// Resets the domain's CPU usage counters and re-enqueues its
    /// threads into the scheduler.
    fn unthrottle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError>;
}
