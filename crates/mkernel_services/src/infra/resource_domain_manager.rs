use mkernel_domain::error::KernelError;
use mkernel_domain::resource::{
    BudgetStatus, DomainId, ResourceDomain, ResourceLimit, ResourceUsage, ThreadList,
};
use mkernel_domain::thread::ThreadId;

/// Manages resource domains — container-like groupings of threads with
/// shared resource policies.
///
/// Resource domains enforce CPU quotas and thread limits to prevent
/// starvation between competing workloads. This trait does **not**
/// interact with the scheduler or thread manager directly; the services
/// layer coordinates domain policy enforcement across subsystems.
pub trait ResourceDomainManager {
    /// Create a new resource domain with the given limits.
    fn create_domain(&mut self, limit: ResourceLimit) -> Result<DomainId, KernelError>;

    /// Destroy a resource domain.
    ///
    /// All threads must be removed from the domain before destruction,
    /// otherwise returns `KernelError::InvalidArgument`.
    fn destroy_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError>;

    /// Assign (register) a thread into a resource domain.
    fn assign_thread(
        &mut self,
        domain_id: DomainId,
        thread_id: ThreadId,
    ) -> Result<(), KernelError>;

    /// Remove a thread from a resource domain.
    fn remove_thread(
        &mut self,
        domain_id: DomainId,
        thread_id: ThreadId,
    ) -> Result<(), KernelError>;

    /// Update the resource limits for a domain.
    fn set_resource_limit(
        &mut self,
        domain_id: DomainId,
        limit: ResourceLimit,
    ) -> Result<(), KernelError>;

    /// Retrieve the current resource usage snapshot for a domain.
    fn get_usage(&self, domain_id: DomainId) -> Result<ResourceUsage, KernelError>;

    /// Retrieve the full resource domain descriptor.
    fn get_domain(&self, domain_id: DomainId) -> Result<ResourceDomain, KernelError>;

    /// Record CPU time consumed by a domain during the last quantum.
    ///
    /// Adds `delta_us` to the domain's cumulative `cpu_used_us` counter.
    fn record_cpu_time(
        &mut self,
        domain_id: DomainId,
        delta_us: u64,
    ) -> Result<(), KernelError>;

    /// Check whether a domain has exceeded its CPU budget.
    fn check_budget(&self, domain_id: DomainId) -> Result<BudgetStatus, KernelError>;

    /// Reset the domain's usage counters at the start of a new scheduling period.
    fn reset_usage(&mut self, domain_id: DomainId) -> Result<(), KernelError>;

    /// List all thread IDs currently assigned to a domain.
    fn list_threads(&self, domain_id: DomainId) -> Result<ThreadList, KernelError>;
}
