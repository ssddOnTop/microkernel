use crate::thread::ThreadId;

/// Unique identifier for a resource domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DomainId(pub u64);

/// Policy limits applied to a resource domain.
///
/// Enforced by the kernel to prevent resource starvation between domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceLimit {
    /// Maximum number of threads allowed in this domain.
    pub max_threads: u32,
    /// Maximum cumulative CPU time in microseconds per scheduling period.
    pub cpu_quota_us: u64,
}

/// Snapshot of current resource consumption within a domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceUsage {
    /// Number of threads currently active in this domain.
    pub active_threads: u32,
    /// CPU time consumed in microseconds during the current period.
    pub cpu_used_us: u64,
}

/// A per-tick CPU time accounting record.
///
/// Passed to the resource domain manager to track how much CPU time
/// a domain consumed during the last scheduling quantum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuTimeRecord {
    /// The domain being accounted.
    pub domain_id: DomainId,
    /// CPU time consumed since the last accounting event, in microseconds.
    pub delta_us: u64,
}

/// Whether a resource domain is within or has exceeded its CPU budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetStatus {
    /// The domain has remaining CPU budget.
    WithinBudget,
    /// The domain has exhausted its CPU quota for the current period.
    Exceeded,
}

/// A resource domain groups threads under shared resource policies,
/// enabling container-like isolation and fair resource distribution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceDomain {
    pub id: DomainId,
    pub limit: ResourceLimit,
    pub usage: ResourceUsage,
}

/// Maximum number of threads that can belong to a single resource domain.
pub const MAX_DOMAIN_THREADS: usize = 64;

/// A fixed-size list of thread IDs belonging to a domain.
///
/// Returned by `ResourceDomainManager::list_threads`. The first `len`
/// entries in `threads` are valid; the rest are undefined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreadList {
    pub threads: [ThreadId; MAX_DOMAIN_THREADS],
    /// Number of valid thread entries.
    pub len: usize,
}
