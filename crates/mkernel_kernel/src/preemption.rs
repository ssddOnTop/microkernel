use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::InterruptContext;
use mkernel_domain::scheduling::{CoreId, PreemptionAction};
use mkernel_services::hal::{ContextSwitch, Timer};
use mkernel_services::infra::{ResourceDomainManager, Scheduler, ThreadManager};
use mkernel_services::services::PreemptionHandler;

/// Designated timer interrupt vector number.
///
/// In a real system this would be configured during HAL init.
/// For the simulated environment we use a well-known constant.
const TIMER_VECTOR: u16 = 32;

/// Microseconds per timer tick for CPU accounting.
///
/// Configurable per deployment; 1000 us = 1 ms per tick is a
/// reasonable default for the simulated environment.
const TICK_US: u64 = 1000;

/// Concrete implementation of `PreemptionHandler`.
///
/// Composes `Timer`, `Scheduler`, `ContextSwitch`, `ResourceDomainManager`,
/// and `ThreadManager` to implement the kernel preemption hot path.
pub struct PreemptionHandlerImpl<'a, T, S, CS, RDM, TM>
where
    T: Timer,
    S: Scheduler,
    CS: ContextSwitch,
    RDM: ResourceDomainManager,
    TM: ThreadManager,
{
    timer: &'a mut T,
    scheduler: &'a mut S,
    ctx_switch: &'a mut CS,
    res_mgr: &'a mut RDM,
    thread_mgr: &'a TM,
}

impl<'a, T, S, CS, RDM, TM> PreemptionHandlerImpl<'a, T, S, CS, RDM, TM>
where
    T: Timer,
    S: Scheduler,
    CS: ContextSwitch,
    RDM: ResourceDomainManager,
    TM: ThreadManager,
{
    pub fn new(
        timer: &'a mut T,
        scheduler: &'a mut S,
        ctx_switch: &'a mut CS,
        res_mgr: &'a mut RDM,
        thread_mgr: &'a TM,
    ) -> Self {
        Self {
            timer,
            scheduler,
            ctx_switch,
            res_mgr,
            thread_mgr,
        }
    }
}

impl<T, S, CS, RDM, TM> PreemptionHandler for PreemptionHandlerImpl<'_, T, S, CS, RDM, TM>
where
    T: Timer,
    S: Scheduler,
    CS: ContextSwitch,
    RDM: ResourceDomainManager,
    TM: ThreadManager,
{
    fn handle_timer_tick(&mut self, core_id: CoreId) -> Result<(), KernelError> {
        // 1. Acknowledge the timer interrupt.
        self.timer.acknowledge_interrupt(core_id)?;

        // 2. Check if there's a thread currently running.
        let current_tid = match self.scheduler.get_current_thread(core_id)? {
            Some(tid) => tid,
            None => return Ok(()), // Core is idle, nothing to do.
        };

        // 3. Account CPU time to the thread's domain.
        let thread = self.thread_mgr.get_thread(current_tid)?;
        self.res_mgr
            .record_cpu_time(thread.domain_id, TICK_US)?;

        // 4. Check budget (informational — throttling is done by ResourceEnforcement).
        let _ = self.res_mgr.check_budget(thread.domain_id)?;

        // 5. Ask the scheduler for a preemption decision.
        let action = self.scheduler.tick(core_id)?;

        match action {
            PreemptionAction::Continue => {
                // Current thread keeps running.
                Ok(())
            }
            PreemptionAction::SwitchTo(next_tid) => {
                // Save current context.
                let saved_frame = self.ctx_switch.save_context(current_tid)?;
                self.ctx_switch.restore_context(current_tid, &saved_frame)?;

                // Restore next thread's context.
                let next_frame = self.ctx_switch.save_context(next_tid)?;
                self.ctx_switch.restore_context(next_tid, &next_frame)?;

                Ok(())
            }
            PreemptionAction::Idle => {
                // No more runnable threads — save context and idle.
                let saved_frame = self.ctx_switch.save_context(current_tid)?;
                self.ctx_switch.restore_context(current_tid, &saved_frame)?;
                Ok(())
            }
        }
    }

    fn handle_interrupt(&mut self, context: InterruptContext) -> Result<(), KernelError> {
        if context.vector.0 == TIMER_VECTOR {
            self.handle_timer_tick(context.core_id)
        } else {
            // For non-timer interrupts, just return Ok.
            // Future: dispatch to registered interrupt handlers.
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkernel_domain::hal_types::{InterruptVector, TimerTick};
    use mkernel_domain::resource::ResourceLimit;
    use mkernel_domain::thread::ThreadPriority;
    use mkernel_hal::{ContextSwitchImpl, TimerImpl};
    use mkernel_infra::{ResourceDomainManagerImpl, SchedulerImpl, ThreadManagerImpl};

    struct TestEnv {
        timer: TimerImpl,
        sched: SchedulerImpl,
        cs: ContextSwitchImpl,
        rdm: ResourceDomainManagerImpl,
        tm: ThreadManagerImpl,
    }

    impl TestEnv {
        fn new() -> Self {
            let mut timer = TimerImpl::new();
            timer.init(CoreId(0)).unwrap();
            timer.set_deadline(CoreId(0), TimerTick(1)).unwrap();

            let mut sched = SchedulerImpl::new();
            sched.activate_core(CoreId(0)).unwrap();

            Self {
                timer,
                sched,
                cs: ContextSwitchImpl::new(),
                rdm: ResourceDomainManagerImpl::new(),
                tm: ThreadManagerImpl::new(),
            }
        }
    }

    #[test]
    fn timer_tick_on_idle_core() {
        let mut env = TestEnv::new();
        let mut ph = PreemptionHandlerImpl::new(
            &mut env.timer,
            &mut env.sched,
            &mut env.cs,
            &mut env.rdm,
            &env.tm,
        );

        // No thread running — should return Ok.
        ph.handle_timer_tick(CoreId(0)).unwrap();
    }

    #[test]
    fn timer_tick_accounts_cpu_time() {
        let mut env = TestEnv::new();
        let domain = env
            .rdm
            .create_domain(ResourceLimit {
                max_threads: 16,
                cpu_quota_us: 100_000,
            })
            .unwrap();
        let tid = env
            .tm
            .create_thread(domain, ThreadPriority(5), 0x1000, 0x2000)
            .unwrap();
        env.rdm.assign_thread(domain, tid).unwrap();
        env.cs.init_context(tid, 0x1000, 0x2000).unwrap();
        env.sched.enqueue(CoreId(0), tid).unwrap();
        env.sched.dequeue_next(CoreId(0)).unwrap(); // make it current

        {
            let mut ph = PreemptionHandlerImpl::new(
                &mut env.timer,
                &mut env.sched,
                &mut env.cs,
                &mut env.rdm,
                &env.tm,
            );
            ph.handle_timer_tick(CoreId(0)).unwrap();
        }

        assert_eq!(env.rdm.get_usage(domain).unwrap().cpu_used_us, TICK_US);
    }

    #[test]
    fn handle_interrupt_routes_timer() {
        let mut env = TestEnv::new();
        let mut ph = PreemptionHandlerImpl::new(
            &mut env.timer,
            &mut env.sched,
            &mut env.cs,
            &mut env.rdm,
            &env.tm,
        );

        let ctx = InterruptContext {
            vector: InterruptVector(TIMER_VECTOR),
            core_id: CoreId(0),
            interrupted_thread: None,
        };
        ph.handle_interrupt(ctx).unwrap();
    }

    #[test]
    fn handle_interrupt_ignores_unknown_vector() {
        let mut env = TestEnv::new();
        let mut ph = PreemptionHandlerImpl::new(
            &mut env.timer,
            &mut env.sched,
            &mut env.cs,
            &mut env.rdm,
            &env.tm,
        );

        let ctx = InterruptContext {
            vector: InterruptVector(99),
            core_id: CoreId(0),
            interrupted_thread: None,
        };
        ph.handle_interrupt(ctx).unwrap();
    }

    #[test]
    fn timer_tick_preempts_after_time_slice() {
        let mut env = TestEnv::new();
        let domain = env
            .rdm
            .create_domain(ResourceLimit {
                max_threads: 16,
                cpu_quota_us: 100_000,
            })
            .unwrap();

        let tid1 = env
            .tm
            .create_thread(domain, ThreadPriority(5), 0x1000, 0x2000)
            .unwrap();
        let tid2 = env
            .tm
            .create_thread(domain, ThreadPriority(5), 0x3000, 0x4000)
            .unwrap();
        env.rdm.assign_thread(domain, tid1).unwrap();
        env.rdm.assign_thread(domain, tid2).unwrap();
        env.cs.init_context(tid1, 0x1000, 0x2000).unwrap();
        env.cs.init_context(tid2, 0x3000, 0x4000).unwrap();

        // Set time slice to 2 ticks.
        use mkernel_domain::scheduling::TimeSlice;
        env.sched
            .set_time_slice(CoreId(0), TimeSlice(2))
            .unwrap();

        env.sched.enqueue(CoreId(0), tid1).unwrap();
        env.sched.enqueue(CoreId(0), tid2).unwrap();
        env.sched.dequeue_next(CoreId(0)).unwrap(); // tid1 is current

        // Tick 1: should continue.
        {
            let mut ph = PreemptionHandlerImpl::new(
                &mut env.timer,
                &mut env.sched,
                &mut env.cs,
                &mut env.rdm,
                &env.tm,
            );
            ph.handle_timer_tick(CoreId(0)).unwrap();
        }
        assert_eq!(
            env.sched.get_current_thread(CoreId(0)).unwrap(),
            Some(tid1)
        );

        // Tick 2: time slice expires, should switch to tid2.
        {
            let mut ph = PreemptionHandlerImpl::new(
                &mut env.timer,
                &mut env.sched,
                &mut env.cs,
                &mut env.rdm,
                &env.tm,
            );
            ph.handle_timer_tick(CoreId(0)).unwrap();
        }
        assert_eq!(
            env.sched.get_current_thread(CoreId(0)).unwrap(),
            Some(tid2)
        );
    }
}
