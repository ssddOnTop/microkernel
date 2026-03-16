use mkernel_domain::error::KernelError;
use mkernel_domain::resource::{
    BudgetStatus, DomainId, ResourceDomain, ResourceLimit, ResourceUsage, ThreadList,
    MAX_DOMAIN_THREADS,
};
use mkernel_domain::thread::ThreadId;
use mkernel_services::infra::ResourceDomainManager;

/// Maximum number of resource domains.
const MAX_DOMAINS: usize = 64;

/// Maximum number of threads tracked per domain.
const MAX_THREADS_PER_DOMAIN: usize = 64;

/// Internal domain state including thread membership.
#[derive(Clone)]
struct DomainState {
    domain: ResourceDomain,
    /// Fixed-size thread membership list.
    members: [ThreadId; MAX_THREADS_PER_DOMAIN],
    member_count: usize,
}

impl DomainState {
    fn new(id: DomainId, limit: ResourceLimit) -> Self {
        Self {
            domain: ResourceDomain {
                id,
                limit,
                usage: ResourceUsage {
                    active_threads: 0,
                    cpu_used_us: 0,
                },
            },
            members: [ThreadId(0); MAX_THREADS_PER_DOMAIN],
            member_count: 0,
        }
    }

    fn has_member(&self, tid: ThreadId) -> bool {
        (0..self.member_count).any(|i| self.members[i] == tid)
    }

    fn add_member(&mut self, tid: ThreadId) -> Result<(), KernelError> {
        if self.has_member(tid) {
            return Err(KernelError::InvalidArgument);
        }
        if self.member_count >= MAX_THREADS_PER_DOMAIN {
            return Err(KernelError::ResourceExhausted);
        }
        if self.domain.usage.active_threads >= self.domain.limit.max_threads {
            return Err(KernelError::ResourceExhausted);
        }
        self.members[self.member_count] = tid;
        self.member_count += 1;
        self.domain.usage.active_threads += 1;
        Ok(())
    }

    fn remove_member(&mut self, tid: ThreadId) -> Result<(), KernelError> {
        let pos = (0..self.member_count)
            .find(|&i| self.members[i] == tid)
            .ok_or(KernelError::NotFound)?;

        // Swap-remove: replace with last element.
        self.member_count -= 1;
        self.members[pos] = self.members[self.member_count];
        self.members[self.member_count] = ThreadId(0);
        self.domain.usage.active_threads -= 1;
        Ok(())
    }
}

/// Slot in the domain table.
type DomainSlot = Option<DomainState>;

/// Concrete implementation of `ResourceDomainManager`.
pub struct ResourceDomainManagerImpl {
    domains: [DomainSlot; MAX_DOMAINS],
    next_id: u64,
}

impl ResourceDomainManagerImpl {
    /// Create a new, empty resource domain manager.
    pub const fn new() -> Self {
        Self {
            domains: [const { None }; MAX_DOMAINS],
            next_id: 1,
        }
    }

    fn find_domain(&self, id: DomainId) -> Option<usize> {
        self.domains
            .iter()
            .position(|slot| matches!(slot, Some(ds) if ds.domain.id == id))
    }

    fn find_free_slot(&self) -> Option<usize> {
        self.domains.iter().position(|slot| slot.is_none())
    }
}

impl ResourceDomainManager for ResourceDomainManagerImpl {
    fn create_domain(&mut self, limit: ResourceLimit) -> Result<DomainId, KernelError> {
        let slot_idx = self
            .find_free_slot()
            .ok_or(KernelError::ResourceExhausted)?;
        let id = DomainId(self.next_id);
        self.next_id += 1;
        self.domains[slot_idx] = Some(DomainState::new(id, limit));
        Ok(id)
    }

    fn destroy_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        let ds = self.domains[idx].as_ref().unwrap();
        if ds.member_count > 0 {
            return Err(KernelError::InvalidArgument);
        }
        self.domains[idx] = None;
        Ok(())
    }

    fn assign_thread(
        &mut self,
        domain_id: DomainId,
        thread_id: ThreadId,
    ) -> Result<(), KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        self.domains[idx].as_mut().unwrap().add_member(thread_id)
    }

    fn remove_thread(
        &mut self,
        domain_id: DomainId,
        thread_id: ThreadId,
    ) -> Result<(), KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        self.domains[idx].as_mut().unwrap().remove_member(thread_id)
    }

    fn set_resource_limit(
        &mut self,
        domain_id: DomainId,
        limit: ResourceLimit,
    ) -> Result<(), KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        self.domains[idx].as_mut().unwrap().domain.limit = limit;
        Ok(())
    }

    fn get_usage(&self, domain_id: DomainId) -> Result<ResourceUsage, KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        Ok(self.domains[idx].as_ref().unwrap().domain.usage)
    }

    fn get_domain(&self, domain_id: DomainId) -> Result<ResourceDomain, KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        Ok(self.domains[idx].as_ref().unwrap().domain)
    }

    fn record_cpu_time(
        &mut self,
        domain_id: DomainId,
        delta_us: u64,
    ) -> Result<(), KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        let ds = self.domains[idx].as_mut().unwrap();
        ds.domain.usage.cpu_used_us = ds.domain.usage.cpu_used_us.saturating_add(delta_us);
        Ok(())
    }

    fn check_budget(&self, domain_id: DomainId) -> Result<BudgetStatus, KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        let ds = self.domains[idx].as_ref().unwrap();
        if ds.domain.usage.cpu_used_us >= ds.domain.limit.cpu_quota_us {
            Ok(BudgetStatus::Exceeded)
        } else {
            Ok(BudgetStatus::WithinBudget)
        }
    }

    fn reset_usage(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        self.domains[idx].as_mut().unwrap().domain.usage.cpu_used_us = 0;
        Ok(())
    }

    fn list_threads(&self, domain_id: DomainId) -> Result<ThreadList, KernelError> {
        let idx = self
            .find_domain(domain_id)
            .ok_or(KernelError::InvalidDomain)?;
        let ds = self.domains[idx].as_ref().unwrap();
        let mut list = ThreadList {
            threads: [ThreadId(0); MAX_DOMAIN_THREADS],
            len: ds.member_count,
        };
        for i in 0..ds.member_count {
            list.threads[i] = ds.members[i];
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_limit() -> ResourceLimit {
        ResourceLimit {
            max_threads: 16,
            cpu_quota_us: 100_000,
        }
    }

    #[test]
    fn create_and_get_domain() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let id = mgr.create_domain(default_limit()).unwrap();
        let domain = mgr.get_domain(id).unwrap();
        assert_eq!(domain.id, id);
        assert_eq!(domain.limit.max_threads, 16);
        assert_eq!(domain.usage.active_threads, 0);
    }

    #[test]
    fn assign_and_remove_thread() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let id = mgr.create_domain(default_limit()).unwrap();

        mgr.assign_thread(id, ThreadId(1)).unwrap();
        assert_eq!(mgr.get_usage(id).unwrap().active_threads, 1);

        mgr.remove_thread(id, ThreadId(1)).unwrap();
        assert_eq!(mgr.get_usage(id).unwrap().active_threads, 0);
    }

    #[test]
    fn destroy_with_members_fails() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let id = mgr.create_domain(default_limit()).unwrap();
        mgr.assign_thread(id, ThreadId(1)).unwrap();
        assert_eq!(mgr.destroy_domain(id), Err(KernelError::InvalidArgument));
    }

    #[test]
    fn destroy_empty_succeeds() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let id = mgr.create_domain(default_limit()).unwrap();
        mgr.destroy_domain(id).unwrap();
        assert_eq!(mgr.get_domain(id), Err(KernelError::InvalidDomain));
    }

    #[test]
    fn thread_limit_enforced() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let limit = ResourceLimit {
            max_threads: 2,
            cpu_quota_us: 100_000,
        };
        let id = mgr.create_domain(limit).unwrap();

        mgr.assign_thread(id, ThreadId(1)).unwrap();
        mgr.assign_thread(id, ThreadId(2)).unwrap();
        assert_eq!(
            mgr.assign_thread(id, ThreadId(3)),
            Err(KernelError::ResourceExhausted)
        );
    }

    #[test]
    fn cpu_time_recording_and_budget() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let limit = ResourceLimit {
            max_threads: 16,
            cpu_quota_us: 1000,
        };
        let id = mgr.create_domain(limit).unwrap();

        mgr.record_cpu_time(id, 500).unwrap();
        assert_eq!(mgr.check_budget(id).unwrap(), BudgetStatus::WithinBudget);

        mgr.record_cpu_time(id, 600).unwrap();
        assert_eq!(mgr.check_budget(id).unwrap(), BudgetStatus::Exceeded);

        mgr.reset_usage(id).unwrap();
        assert_eq!(mgr.check_budget(id).unwrap(), BudgetStatus::WithinBudget);
        assert_eq!(mgr.get_usage(id).unwrap().cpu_used_us, 0);
    }

    #[test]
    fn set_resource_limit() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let id = mgr.create_domain(default_limit()).unwrap();

        let new_limit = ResourceLimit {
            max_threads: 32,
            cpu_quota_us: 200_000,
        };
        mgr.set_resource_limit(id, new_limit).unwrap();

        let domain = mgr.get_domain(id).unwrap();
        assert_eq!(domain.limit.max_threads, 32);
        assert_eq!(domain.limit.cpu_quota_us, 200_000);
    }

    #[test]
    fn duplicate_assign_rejected() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let id = mgr.create_domain(default_limit()).unwrap();
        mgr.assign_thread(id, ThreadId(1)).unwrap();
        assert_eq!(
            mgr.assign_thread(id, ThreadId(1)),
            Err(KernelError::InvalidArgument)
        );
    }

    #[test]
    fn list_threads_returns_members() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let id = mgr.create_domain(default_limit()).unwrap();

        mgr.assign_thread(id, ThreadId(10)).unwrap();
        mgr.assign_thread(id, ThreadId(20)).unwrap();
        mgr.assign_thread(id, ThreadId(30)).unwrap();

        let list = mgr.list_threads(id).unwrap();
        assert_eq!(list.len, 3);
        assert_eq!(list.threads[0], ThreadId(10));
        assert_eq!(list.threads[1], ThreadId(20));
        assert_eq!(list.threads[2], ThreadId(30));
    }

    #[test]
    fn list_threads_empty_domain() {
        let mut mgr = ResourceDomainManagerImpl::new();
        let id = mgr.create_domain(default_limit()).unwrap();
        let list = mgr.list_threads(id).unwrap();
        assert_eq!(list.len, 0);
    }
}
