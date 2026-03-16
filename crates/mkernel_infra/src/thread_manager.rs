use mkernel_domain::error::KernelError;
use mkernel_domain::resource::DomainId;
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{BlockedReason, Thread, ThreadId, ThreadPriority, ThreadState};
use mkernel_services::infra::ThreadManager;

/// Maximum number of threads the kernel can manage simultaneously.
const MAX_THREADS: usize = 256;

/// Slot in the thread table: `None` means the slot is free.
type ThreadSlot = Option<Thread>;

/// Concrete implementation of `ThreadManager` using a fixed-size thread table.
///
/// Threads are stored in a flat array indexed by linear scan. The `next_id`
/// counter monotonically increases to guarantee unique `ThreadId` values
/// even after threads are terminated and their slots reclaimed.
pub struct ThreadManagerImpl {
    threads: [ThreadSlot; MAX_THREADS],
    next_id: u64,
}

impl ThreadManagerImpl {
    /// Create a new, empty thread manager.
    pub const fn new() -> Self {
        Self {
            threads: [None; MAX_THREADS],
            next_id: 1, // 0 is reserved as "no thread"
        }
    }

    /// Find the slot index for a given `ThreadId`, or `None` if not found.
    fn find_slot(&self, thread_id: ThreadId) -> Option<usize> {
        self.threads.iter().position(|slot| {
            matches!(slot, Some(t) if t.id == thread_id)
        })
    }

    /// Find a free slot index, or `None` if the table is full.
    fn find_free_slot(&self) -> Option<usize> {
        self.threads.iter().position(|slot| slot.is_none())
    }
}

impl ThreadManager for ThreadManagerImpl {
    fn create_thread(
        &mut self,
        domain_id: DomainId,
        priority: ThreadPriority,
        _entry_point: usize,
        _stack_pointer: usize,
    ) -> Result<ThreadId, KernelError> {
        let slot_idx = self.find_free_slot().ok_or(KernelError::ResourceExhausted)?;

        let id = ThreadId(self.next_id);
        self.next_id += 1;

        self.threads[slot_idx] = Some(Thread {
            id,
            state: ThreadState::Ready,
            priority,
            domain_id,
            core_affinity: None,
            blocked_reason: None,
        });

        Ok(id)
    }

    fn terminate_thread(&mut self, thread_id: ThreadId) -> Result<(), KernelError> {
        let idx = self.find_slot(thread_id).ok_or(KernelError::InvalidThread)?;
        let thread = self.threads[idx].as_mut().unwrap();

        // A thread that is already terminated cannot be terminated again.
        if thread.state == ThreadState::Terminated {
            return Err(KernelError::InvalidThread);
        }

        thread.state = ThreadState::Terminated;
        thread.blocked_reason = None;

        // Free the slot so it can be reused.
        self.threads[idx] = None;

        Ok(())
    }

    fn get_thread_state(&self, thread_id: ThreadId) -> Result<ThreadState, KernelError> {
        let idx = self.find_slot(thread_id).ok_or(KernelError::InvalidThread)?;
        Ok(self.threads[idx].unwrap().state)
    }

    fn get_thread(&self, thread_id: ThreadId) -> Result<Thread, KernelError> {
        let idx = self.find_slot(thread_id).ok_or(KernelError::InvalidThread)?;
        Ok(self.threads[idx].unwrap())
    }

    fn set_thread_priority(
        &mut self,
        thread_id: ThreadId,
        priority: ThreadPriority,
    ) -> Result<(), KernelError> {
        let idx = self.find_slot(thread_id).ok_or(KernelError::InvalidThread)?;
        let thread = self.threads[idx].as_mut().unwrap();

        if thread.state == ThreadState::Terminated {
            return Err(KernelError::InvalidThread);
        }

        thread.priority = priority;
        Ok(())
    }

    fn suspend_thread(&mut self, thread_id: ThreadId) -> Result<(), KernelError> {
        let idx = self.find_slot(thread_id).ok_or(KernelError::InvalidThread)?;
        let thread = self.threads[idx].as_mut().unwrap();

        match thread.state {
            ThreadState::Ready | ThreadState::Running | ThreadState::Blocked => {
                thread.state = ThreadState::Suspended;
                Ok(())
            }
            ThreadState::Suspended => Ok(()), // idempotent
            ThreadState::Terminated => Err(KernelError::InvalidThread),
        }
    }

    fn resume_thread(&mut self, thread_id: ThreadId) -> Result<(), KernelError> {
        let idx = self.find_slot(thread_id).ok_or(KernelError::InvalidThread)?;
        let thread = self.threads[idx].as_mut().unwrap();

        match thread.state {
            ThreadState::Suspended | ThreadState::Blocked => {
                thread.state = ThreadState::Ready;
                thread.blocked_reason = None;
                Ok(())
            }
            ThreadState::Ready => Ok(()), // idempotent
            ThreadState::Running => Ok(()), // already active
            ThreadState::Terminated => Err(KernelError::InvalidThread),
        }
    }

    fn set_core_affinity(
        &mut self,
        thread_id: ThreadId,
        core_id: Option<CoreId>,
    ) -> Result<(), KernelError> {
        let idx = self.find_slot(thread_id).ok_or(KernelError::InvalidThread)?;
        let thread = self.threads[idx].as_mut().unwrap();

        if thread.state == ThreadState::Terminated {
            return Err(KernelError::InvalidThread);
        }

        thread.core_affinity = core_id;
        Ok(())
    }

    fn set_blocked_reason(
        &mut self,
        thread_id: ThreadId,
        reason: Option<BlockedReason>,
    ) -> Result<(), KernelError> {
        let idx = self.find_slot(thread_id).ok_or(KernelError::InvalidThread)?;
        let thread = self.threads[idx].as_mut().unwrap();

        if thread.state == ThreadState::Terminated {
            return Err(KernelError::InvalidThread);
        }

        // If setting a reason, transition to Blocked.
        // If clearing (None), the caller is responsible for also resuming.
        if reason.is_some() {
            thread.state = ThreadState::Blocked;
        }
        thread.blocked_reason = reason;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_get_thread() {
        let mut mgr = ThreadManagerImpl::new();
        let id = mgr
            .create_thread(DomainId(1), ThreadPriority(10), 0x1000, 0x2000)
            .unwrap();

        let thread = mgr.get_thread(id).unwrap();
        assert_eq!(thread.id, id);
        assert_eq!(thread.state, ThreadState::Ready);
        assert_eq!(thread.priority, ThreadPriority(10));
        assert_eq!(thread.domain_id, DomainId(1));
        assert!(thread.core_affinity.is_none());
        assert!(thread.blocked_reason.is_none());
    }

    #[test]
    fn unique_thread_ids() {
        let mut mgr = ThreadManagerImpl::new();
        let id1 = mgr
            .create_thread(DomainId(1), ThreadPriority(5), 0, 0)
            .unwrap();
        let id2 = mgr
            .create_thread(DomainId(1), ThreadPriority(5), 0, 0)
            .unwrap();
        assert_ne!(id1, id2);
    }

    #[test]
    fn terminate_frees_slot() {
        let mut mgr = ThreadManagerImpl::new();
        let id = mgr
            .create_thread(DomainId(1), ThreadPriority(5), 0, 0)
            .unwrap();
        mgr.terminate_thread(id).unwrap();
        assert_eq!(mgr.get_thread(id), Err(KernelError::InvalidThread));
    }

    #[test]
    fn suspend_and_resume() {
        let mut mgr = ThreadManagerImpl::new();
        let id = mgr
            .create_thread(DomainId(1), ThreadPriority(5), 0, 0)
            .unwrap();

        mgr.suspend_thread(id).unwrap();
        assert_eq!(mgr.get_thread_state(id).unwrap(), ThreadState::Suspended);

        mgr.resume_thread(id).unwrap();
        assert_eq!(mgr.get_thread_state(id).unwrap(), ThreadState::Ready);
    }

    #[test]
    fn set_blocked_reason_transitions_state() {
        let mut mgr = ThreadManagerImpl::new();
        let id = mgr
            .create_thread(DomainId(1), ThreadPriority(5), 0, 0)
            .unwrap();

        use mkernel_domain::ipc::EndpointId;
        let reason = BlockedReason::IpcReceive(EndpointId(42));
        mgr.set_blocked_reason(id, Some(reason)).unwrap();

        let thread = mgr.get_thread(id).unwrap();
        assert_eq!(thread.state, ThreadState::Blocked);
        assert_eq!(thread.blocked_reason, Some(reason));
    }

    #[test]
    fn resource_exhausted_when_full() {
        let mut mgr = ThreadManagerImpl::new();
        for _ in 0..MAX_THREADS {
            mgr.create_thread(DomainId(1), ThreadPriority(5), 0, 0)
                .unwrap();
        }
        let result = mgr.create_thread(DomainId(1), ThreadPriority(5), 0, 0);
        assert_eq!(result, Err(KernelError::ResourceExhausted));
    }

    #[test]
    fn set_priority() {
        let mut mgr = ThreadManagerImpl::new();
        let id = mgr
            .create_thread(DomainId(1), ThreadPriority(5), 0, 0)
            .unwrap();
        mgr.set_thread_priority(id, ThreadPriority(200)).unwrap();
        assert_eq!(mgr.get_thread(id).unwrap().priority, ThreadPriority(200));
    }

    #[test]
    fn set_core_affinity() {
        let mut mgr = ThreadManagerImpl::new();
        let id = mgr
            .create_thread(DomainId(1), ThreadPriority(5), 0, 0)
            .unwrap();
        mgr.set_core_affinity(id, Some(CoreId(3))).unwrap();
        assert_eq!(mgr.get_thread(id).unwrap().core_affinity, Some(CoreId(3)));
    }
}
