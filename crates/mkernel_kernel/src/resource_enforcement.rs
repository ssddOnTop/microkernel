use mkernel_domain::error::KernelError;
use mkernel_domain::resource::{BudgetStatus, DomainId};
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::ThreadId;
use mkernel_services::infra::{ResourceDomainManager, Scheduler, ThreadManager};
use mkernel_services::services::ResourceEnforcement;

/// Concrete implementation of `ResourceEnforcement`.
///
/// Composes `ResourceDomainManager`, `Scheduler`, and `ThreadManager`
/// to enforce per-domain CPU quotas.
pub struct ResourceEnforcementImpl<'a, RDM, S, TM>
where
    RDM: ResourceDomainManager,
    S: Scheduler,
    TM: ThreadManager,
{
    res_mgr: &'a mut RDM,
    scheduler: &'a mut S,
    thread_mgr: &'a TM,
}

impl<'a, RDM, S, TM> ResourceEnforcementImpl<'a, RDM, S, TM>
where
    RDM: ResourceDomainManager,
    S: Scheduler,
    TM: ThreadManager,
{
    pub fn new(res_mgr: &'a mut RDM, scheduler: &'a mut S, thread_mgr: &'a TM) -> Self {
        Self {
            res_mgr,
            scheduler,
            thread_mgr,
        }
    }
}

impl<RDM, S, TM> ResourceEnforcement for ResourceEnforcementImpl<'_, RDM, S, TM>
where
    RDM: ResourceDomainManager,
    S: Scheduler,
    TM: ThreadManager,
{
    fn account_tick(
        &mut self,
        _core_id: CoreId,
        current_thread: ThreadId,
        delta_us: u64,
    ) -> Result<BudgetStatus, KernelError> {
        let thread = self.thread_mgr.get_thread(current_thread)?;
        self.res_mgr
            .record_cpu_time(thread.domain_id, delta_us)?;
        self.res_mgr.check_budget(thread.domain_id)
    }

    fn throttle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let list = self.res_mgr.list_threads(domain_id)?;
        for i in 0..list.len {
            // Ignore NotFound — thread may not currently be in a queue.
            match self.scheduler.remove(list.threads[i]) {
                Ok(()) | Err(KernelError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn unthrottle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        self.res_mgr.reset_usage(domain_id)?;
        let list = self.res_mgr.list_threads(domain_id)?;
        for i in 0..list.len {
            let thread = self.thread_mgr.get_thread(list.threads[i])?;
            let core = thread.core_affinity.unwrap_or(CoreId(0));
            self.scheduler.enqueue(core, list.threads[i])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkernel_domain::resource::ResourceLimit;
    use mkernel_domain::thread::ThreadPriority;
    use mkernel_infra::{ResourceDomainManagerImpl, SchedulerImpl, ThreadManagerImpl};

    fn setup() -> (
        ThreadManagerImpl,
        ResourceDomainManagerImpl,
        SchedulerImpl,
    ) {
        let tm = ThreadManagerImpl::new();
        let rdm = ResourceDomainManagerImpl::new();
        let mut sched = SchedulerImpl::new();
        sched.activate_core(CoreId(0)).unwrap();
        (tm, rdm, sched)
    }

    #[test]
    fn account_tick_tracks_budget() {
        let (mut tm, mut rdm, mut sched) = setup();
        let domain = rdm
            .create_domain(ResourceLimit {
                max_threads: 16,
                cpu_quota_us: 1000,
            })
            .unwrap();
        let tid = tm
            .create_thread(domain, ThreadPriority(5), 0x1000, 0x2000)
            .unwrap();
        rdm.assign_thread(domain, tid).unwrap();
        sched.enqueue(CoreId(0), tid).unwrap();

        let mut enf = ResourceEnforcementImpl::new(&mut rdm, &mut sched, &tm);

        assert_eq!(
            enf.account_tick(CoreId(0), tid, 500).unwrap(),
            BudgetStatus::WithinBudget
        );
        assert_eq!(
            enf.account_tick(CoreId(0), tid, 600).unwrap(),
            BudgetStatus::Exceeded
        );
    }

    #[test]
    fn throttle_removes_from_scheduler() {
        let (mut tm, mut rdm, mut sched) = setup();
        let domain = rdm
            .create_domain(ResourceLimit {
                max_threads: 16,
                cpu_quota_us: 1000,
            })
            .unwrap();
        let tid = tm
            .create_thread(domain, ThreadPriority(5), 0x1000, 0x2000)
            .unwrap();
        rdm.assign_thread(domain, tid).unwrap();
        sched.enqueue(CoreId(0), tid).unwrap();

        let mut enf = ResourceEnforcementImpl::new(&mut rdm, &mut sched, &tm);
        enf.throttle_domain(domain).unwrap();

        // Thread should no longer be in the queue.
        drop(enf);
        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), None);
    }

    #[test]
    fn unthrottle_re_enqueues() {
        let (mut tm, mut rdm, mut sched) = setup();
        let domain = rdm
            .create_domain(ResourceLimit {
                max_threads: 16,
                cpu_quota_us: 1000,
            })
            .unwrap();
        let tid = tm
            .create_thread(domain, ThreadPriority(5), 0x1000, 0x2000)
            .unwrap();
        rdm.assign_thread(domain, tid).unwrap();

        // Record some usage then throttle.
        rdm.record_cpu_time(domain, 1500).unwrap();

        {
            let mut enf = ResourceEnforcementImpl::new(&mut rdm, &mut sched, &tm);
            enf.throttle_domain(domain).unwrap();
        }

        // Unthrottle should reset usage and re-enqueue.
        {
            let mut enf = ResourceEnforcementImpl::new(&mut rdm, &mut sched, &tm);
            enf.unthrottle_domain(domain).unwrap();
        }

        assert_eq!(rdm.get_usage(domain).unwrap().cpu_used_us, 0);
        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), Some(tid));
    }
}
