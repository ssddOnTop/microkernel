use mkernel_domain::error::KernelError;
use mkernel_domain::scheduling::{CoreId, PreemptionAction, SchedulingPolicy, TimeSlice};
use mkernel_domain::thread::ThreadId;
use mkernel_services::infra::Scheduler;

/// Maximum number of CPU cores supported.
const MAX_CORES: usize = 16;

/// Maximum number of threads in a single core's run queue.
const MAX_QUEUE_LEN: usize = 64;

/// Default time slice in microseconds (10 ms).
const DEFAULT_TIME_SLICE_US: u64 = 10_000;

/// A fixed-size circular queue of `ThreadId` values.
///
/// Used as the per-core run queue. Supports O(1) enqueue/dequeue and
/// O(n) removal by value.
#[derive(Clone)]
struct RunQueue {
    buffer: [ThreadId; MAX_QUEUE_LEN],
    head: usize,
    tail: usize,
    len: usize,
}

impl RunQueue {
    const fn new() -> Self {
        Self {
            buffer: [ThreadId(0); MAX_QUEUE_LEN],
            head: 0,
            tail: 0,
            len: 0,
        }
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn is_full(&self) -> bool {
        self.len == MAX_QUEUE_LEN
    }

    fn enqueue(&mut self, tid: ThreadId) -> Result<(), KernelError> {
        if self.is_full() {
            return Err(KernelError::ResourceExhausted);
        }
        self.buffer[self.tail] = tid;
        self.tail = (self.tail + 1) % MAX_QUEUE_LEN;
        self.len += 1;
        Ok(())
    }

    fn dequeue(&mut self) -> Option<ThreadId> {
        if self.is_empty() {
            return None;
        }
        let tid = self.buffer[self.head];
        self.head = (self.head + 1) % MAX_QUEUE_LEN;
        self.len -= 1;
        Some(tid)
    }

    /// Remove a specific thread from the queue. Returns true if found.
    fn remove(&mut self, tid: ThreadId) -> bool {
        if self.is_empty() {
            return false;
        }

        // Rebuild the queue without the target thread.
        let old_len = self.len;
        let old_head = self.head;
        let mut new_buf = [ThreadId(0); MAX_QUEUE_LEN];
        let mut new_len = 0usize;
        let mut found = false;

        for i in 0..old_len {
            let idx = (old_head + i) % MAX_QUEUE_LEN;
            let entry = self.buffer[idx];
            if entry == tid && !found {
                found = true; // remove only the first occurrence
            } else {
                new_buf[new_len] = entry;
                new_len += 1;
            }
        }

        if found {
            self.buffer = new_buf;
            self.head = 0;
            self.tail = new_len;
            self.len = new_len;
        }

        found
    }

    /// Check whether a thread is present in the queue.
    #[allow(dead_code)]
    fn contains(&self, tid: ThreadId) -> bool {
        for i in 0..self.len {
            let idx = (self.head + i) % MAX_QUEUE_LEN;
            if self.buffer[idx] == tid {
                return true;
            }
        }
        false
    }

    /// Peek at the front of the queue without removing.
    #[allow(dead_code)]
    fn peek(&self) -> Option<ThreadId> {
        if self.is_empty() {
            None
        } else {
            Some(self.buffer[self.head])
        }
    }
}

/// Per-core scheduling state.
#[derive(Clone)]
struct CoreState {
    active: bool,
    queue: RunQueue,
    current_thread: Option<ThreadId>,
    policy: SchedulingPolicy,
    time_slice: TimeSlice,
    ticks_remaining: u64,
}

impl CoreState {
    const fn new() -> Self {
        Self {
            active: false,
            queue: RunQueue::new(),
            current_thread: None,
            policy: SchedulingPolicy::RoundRobin,
            time_slice: TimeSlice(DEFAULT_TIME_SLICE_US),
            ticks_remaining: DEFAULT_TIME_SLICE_US,
        }
    }
}

/// Concrete implementation of `Scheduler` using per-core run queues.
///
/// Supports round-robin, priority, and FIFO scheduling policies.
/// All state is stored in fixed-size arrays with no heap allocation.
pub struct SchedulerImpl {
    cores: [CoreState; MAX_CORES],
}

impl SchedulerImpl {
    /// Create a new scheduler with no active cores.
    pub const fn new() -> Self {
        Self {
            cores: [const { CoreState::new() }; MAX_CORES],
        }
    }

    /// Activate a core so it can participate in scheduling.
    pub fn activate_core(&mut self, core_id: CoreId) -> Result<(), KernelError> {
        let idx = core_id.0 as usize;
        if idx >= MAX_CORES {
            return Err(KernelError::InvalidArgument);
        }
        self.cores[idx].active = true;
        Ok(())
    }

    fn core_state(&self, core_id: CoreId) -> Result<&CoreState, KernelError> {
        let idx = core_id.0 as usize;
        if idx >= MAX_CORES {
            return Err(KernelError::InvalidArgument);
        }
        if !self.cores[idx].active {
            return Err(KernelError::InvalidArgument);
        }
        Ok(&self.cores[idx])
    }

    fn core_state_mut(&mut self, core_id: CoreId) -> Result<&mut CoreState, KernelError> {
        let idx = core_id.0 as usize;
        if idx >= MAX_CORES {
            return Err(KernelError::InvalidArgument);
        }
        if !self.cores[idx].active {
            return Err(KernelError::InvalidArgument);
        }
        Ok(&mut self.cores[idx])
    }
}

impl Scheduler for SchedulerImpl {
    fn enqueue(&mut self, core_id: CoreId, thread_id: ThreadId) -> Result<(), KernelError> {
        let core = self.core_state_mut(core_id)?;
        core.queue.enqueue(thread_id)
    }

    fn dequeue_next(&mut self, core_id: CoreId) -> Result<Option<ThreadId>, KernelError> {
        let core = self.core_state_mut(core_id)?;
        let next = core.queue.dequeue();
        if let Some(tid) = next {
            core.current_thread = Some(tid);
            core.ticks_remaining = core.time_slice.0;
        }
        Ok(next)
    }

    fn tick(&mut self, core_id: CoreId) -> Result<PreemptionAction, KernelError> {
        let core = self.core_state_mut(core_id)?;

        let current = match core.current_thread {
            Some(tid) => tid,
            None => {
                // No thread running. Try to pick one from the queue.
                return if let Some(next) = core.queue.dequeue() {
                    core.current_thread = Some(next);
                    core.ticks_remaining = core.time_slice.0;
                    Ok(PreemptionAction::SwitchTo(next))
                } else {
                    Ok(PreemptionAction::Idle)
                };
            }
        };

        match core.policy {
            SchedulingPolicy::Fifo => {
                // FIFO: never preempt, thread runs until it yields.
                Ok(PreemptionAction::Continue)
            }
            SchedulingPolicy::RoundRobin => {
                core.ticks_remaining = core.ticks_remaining.saturating_sub(1);
                if core.ticks_remaining == 0 {
                    // Time slice expired. Re-enqueue current, pick next.
                    if let Some(next) = core.queue.dequeue() {
                        let _ = core.queue.enqueue(current); // re-enqueue at tail
                        core.current_thread = Some(next);
                        core.ticks_remaining = core.time_slice.0;
                        Ok(PreemptionAction::SwitchTo(next))
                    } else {
                        // Only thread on this core; give it a fresh slice.
                        core.ticks_remaining = core.time_slice.0;
                        Ok(PreemptionAction::Continue)
                    }
                } else {
                    Ok(PreemptionAction::Continue)
                }
            }
            SchedulingPolicy::Priority => {
                // Priority: check if there's a higher-priority thread.
                // Since we don't store priority info here (that's in ThreadManager),
                // we simply check if there's any thread waiting. The orchestration
                // layer can do true priority comparison; here we just preempt on
                // time slice expiry so the orchestrator can re-evaluate.
                core.ticks_remaining = core.ticks_remaining.saturating_sub(1);
                if core.ticks_remaining == 0 {
                    if let Some(next) = core.queue.dequeue() {
                        let _ = core.queue.enqueue(current);
                        core.current_thread = Some(next);
                        core.ticks_remaining = core.time_slice.0;
                        Ok(PreemptionAction::SwitchTo(next))
                    } else {
                        core.ticks_remaining = core.time_slice.0;
                        Ok(PreemptionAction::Continue)
                    }
                } else {
                    Ok(PreemptionAction::Continue)
                }
            }
        }
    }

    fn set_policy(
        &mut self,
        core_id: CoreId,
        policy: SchedulingPolicy,
    ) -> Result<(), KernelError> {
        let core = self.core_state_mut(core_id)?;
        core.policy = policy;
        Ok(())
    }

    fn set_time_slice(
        &mut self,
        core_id: CoreId,
        time_slice: TimeSlice,
    ) -> Result<(), KernelError> {
        let core = self.core_state_mut(core_id)?;
        core.time_slice = time_slice;
        Ok(())
    }

    fn get_current_thread(&self, core_id: CoreId) -> Result<Option<ThreadId>, KernelError> {
        let core = self.core_state(core_id)?;
        Ok(core.current_thread)
    }

    fn remove(&mut self, thread_id: ThreadId) -> Result<(), KernelError> {
        // Search all active cores for the thread.
        for core in self.cores.iter_mut() {
            if !core.active {
                continue;
            }
            // Check if it's the current thread on this core.
            if core.current_thread == Some(thread_id) {
                core.current_thread = None;
                return Ok(());
            }
            // Check the run queue.
            if core.queue.remove(thread_id) {
                return Ok(());
            }
        }
        Err(KernelError::NotFound)
    }

    fn migrate(
        &mut self,
        thread_id: ThreadId,
        from_core: CoreId,
        to_core: CoreId,
    ) -> Result<(), KernelError> {
        // Validate both cores.
        let from_idx = from_core.0 as usize;
        let to_idx = to_core.0 as usize;
        if from_idx >= MAX_CORES || to_idx >= MAX_CORES {
            return Err(KernelError::InvalidArgument);
        }
        if !self.cores[from_idx].active || !self.cores[to_idx].active {
            return Err(KernelError::InvalidArgument);
        }

        // Remove from source queue.
        if !self.cores[from_idx].queue.remove(thread_id) {
            return Err(KernelError::NotFound);
        }

        // Enqueue on destination.
        self.cores[to_idx].queue.enqueue(thread_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> SchedulerImpl {
        let mut sched = SchedulerImpl::new();
        sched.activate_core(CoreId(0)).unwrap();
        sched.activate_core(CoreId(1)).unwrap();
        sched
    }

    #[test]
    fn enqueue_and_dequeue() {
        let mut sched = setup();
        sched.enqueue(CoreId(0), ThreadId(1)).unwrap();
        sched.enqueue(CoreId(0), ThreadId(2)).unwrap();

        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), Some(ThreadId(1)));
        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), Some(ThreadId(2)));
        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), None);
    }

    #[test]
    fn current_thread_tracking() {
        let mut sched = setup();
        assert_eq!(sched.get_current_thread(CoreId(0)).unwrap(), None);

        sched.enqueue(CoreId(0), ThreadId(1)).unwrap();
        sched.dequeue_next(CoreId(0)).unwrap();
        assert_eq!(
            sched.get_current_thread(CoreId(0)).unwrap(),
            Some(ThreadId(1))
        );
    }

    #[test]
    fn round_robin_preemption() {
        let mut sched = setup();
        sched
            .set_time_slice(CoreId(0), TimeSlice(2))
            .unwrap();

        sched.enqueue(CoreId(0), ThreadId(1)).unwrap();
        sched.enqueue(CoreId(0), ThreadId(2)).unwrap();
        sched.dequeue_next(CoreId(0)).unwrap(); // ThreadId(1) is current

        // Tick 1: time remaining goes from 2 to 1.
        assert_eq!(
            sched.tick(CoreId(0)).unwrap(),
            PreemptionAction::Continue
        );

        // Tick 2: time slice expired, switch to ThreadId(2).
        assert_eq!(
            sched.tick(CoreId(0)).unwrap(),
            PreemptionAction::SwitchTo(ThreadId(2))
        );

        // ThreadId(1) should now be re-enqueued. After another 2 ticks, switch back.
        assert_eq!(sched.tick(CoreId(0)).unwrap(), PreemptionAction::Continue);
        assert_eq!(
            sched.tick(CoreId(0)).unwrap(),
            PreemptionAction::SwitchTo(ThreadId(1))
        );
    }

    #[test]
    fn fifo_never_preempts() {
        let mut sched = setup();
        sched
            .set_policy(CoreId(0), SchedulingPolicy::Fifo)
            .unwrap();
        sched
            .set_time_slice(CoreId(0), TimeSlice(1))
            .unwrap();

        sched.enqueue(CoreId(0), ThreadId(1)).unwrap();
        sched.enqueue(CoreId(0), ThreadId(2)).unwrap();
        sched.dequeue_next(CoreId(0)).unwrap();

        // Even with time_slice=1, FIFO should never preempt.
        for _ in 0..10 {
            assert_eq!(
                sched.tick(CoreId(0)).unwrap(),
                PreemptionAction::Continue
            );
        }
    }

    #[test]
    fn idle_when_no_threads() {
        let mut sched = setup();
        assert_eq!(sched.tick(CoreId(0)).unwrap(), PreemptionAction::Idle);
    }

    #[test]
    fn remove_current_thread() {
        let mut sched = setup();
        sched.enqueue(CoreId(0), ThreadId(1)).unwrap();
        sched.dequeue_next(CoreId(0)).unwrap();

        sched.remove(ThreadId(1)).unwrap();
        assert_eq!(sched.get_current_thread(CoreId(0)).unwrap(), None);
    }

    #[test]
    fn remove_from_queue() {
        let mut sched = setup();
        sched.enqueue(CoreId(0), ThreadId(1)).unwrap();
        sched.enqueue(CoreId(0), ThreadId(2)).unwrap();
        sched.enqueue(CoreId(0), ThreadId(3)).unwrap();

        sched.remove(ThreadId(2)).unwrap();

        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), Some(ThreadId(1)));
        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), Some(ThreadId(3)));
        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), None);
    }

    #[test]
    fn migrate_thread() {
        let mut sched = setup();
        sched.enqueue(CoreId(0), ThreadId(1)).unwrap();

        sched.migrate(ThreadId(1), CoreId(0), CoreId(1)).unwrap();

        // Should no longer be on core 0.
        assert_eq!(sched.dequeue_next(CoreId(0)).unwrap(), None);

        // Should be on core 1.
        assert_eq!(sched.dequeue_next(CoreId(1)).unwrap(), Some(ThreadId(1)));
    }

    #[test]
    fn inactive_core_rejected() {
        let mut sched = SchedulerImpl::new();
        // Core 0 is not activated.
        assert_eq!(
            sched.enqueue(CoreId(0), ThreadId(1)),
            Err(KernelError::InvalidArgument)
        );
    }

    #[test]
    fn single_thread_round_robin_continues() {
        let mut sched = setup();
        sched
            .set_time_slice(CoreId(0), TimeSlice(1))
            .unwrap();

        sched.enqueue(CoreId(0), ThreadId(1)).unwrap();
        sched.dequeue_next(CoreId(0)).unwrap();

        // With only one thread, time slice expiry should Continue (no one to switch to).
        assert_eq!(
            sched.tick(CoreId(0)).unwrap(),
            PreemptionAction::Continue
        );
    }
}
