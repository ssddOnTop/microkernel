use mkernel_domain::capability::{CapabilityId, CapabilityRight, ObjectRef};
use mkernel_domain::error::KernelError;
use mkernel_domain::ipc::{EndpointId, Message};
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{BlockedReason, ThreadId};
use mkernel_services::infra::{CapabilityManager, IpcSubsystem, Scheduler, ThreadManager};
use mkernel_services::services::IpcOrchestrator;

/// Concrete implementation of `IpcOrchestrator`.
///
/// Composes `IpcSubsystem`, `ThreadManager`, `Scheduler`, and
/// `CapabilityManager` to provide capability-checked blocking IPC.
pub struct IpcOrchestratorImpl<'a, IPC, TM, S, CM>
where
    IPC: IpcSubsystem,
    TM: ThreadManager,
    S: Scheduler,
    CM: CapabilityManager,
{
    ipc: &'a mut IPC,
    thread_mgr: &'a mut TM,
    scheduler: &'a mut S,
    cap_mgr: &'a mut CM,
}

impl<'a, IPC, TM, S, CM> IpcOrchestratorImpl<'a, IPC, TM, S, CM>
where
    IPC: IpcSubsystem,
    TM: ThreadManager,
    S: Scheduler,
    CM: CapabilityManager,
{
    pub fn new(
        ipc: &'a mut IPC,
        thread_mgr: &'a mut TM,
        scheduler: &'a mut S,
        cap_mgr: &'a mut CM,
    ) -> Self {
        Self {
            ipc,
            thread_mgr,
            scheduler,
            cap_mgr,
        }
    }

    /// Wake all waiters on an endpoint and re-enqueue them.
    fn wake_and_enqueue(&mut self, endpoint: EndpointId) -> Result<(), KernelError> {
        let wake_list = self.ipc.wake_waiters(endpoint)?;
        for i in 0..wake_list.len {
            let tid = wake_list.threads[i];
            self.thread_mgr.resume_thread(tid)?;
            self.thread_mgr.set_blocked_reason(tid, None)?;
            let thread = self.thread_mgr.get_thread(tid)?;
            let core = thread.core_affinity.unwrap_or(CoreId(0));
            self.scheduler.enqueue(core, tid)?;
        }
        Ok(())
    }
}

impl<IPC, TM, S, CM> IpcOrchestrator for IpcOrchestratorImpl<'_, IPC, TM, S, CM>
where
    IPC: IpcSubsystem,
    TM: ThreadManager,
    S: Scheduler,
    CM: CapabilityManager,
{
    fn blocking_send(
        &mut self,
        _caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        message: Message,
    ) -> Result<(), KernelError> {
        // 1. Check Write permission.
        let has = self
            .cap_mgr
            .check_permission(cap_id, CapabilityRight::Write)?;
        if !has {
            return Err(KernelError::PermissionDenied);
        }

        // 2. Send the message.
        self.ipc.send_message(endpoint, message)?;

        // 3. Wake any threads waiting to receive.
        self.wake_and_enqueue(endpoint)?;

        Ok(())
    }

    fn blocking_receive(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        _core_id: CoreId,
    ) -> Result<Message, KernelError> {
        // 1. Check Read permission.
        let has = self
            .cap_mgr
            .check_permission(cap_id, CapabilityRight::Read)?;
        if !has {
            return Err(KernelError::PermissionDenied);
        }

        // 2. Try to receive.
        match self.ipc.receive_message(endpoint) {
            Ok(msg) => Ok(msg),
            Err(KernelError::WouldBlock) => {
                // 3. No message available — block the caller.
                self.thread_mgr.suspend_thread(caller)?;
                self.thread_mgr.set_blocked_reason(
                    caller,
                    Some(BlockedReason::IpcReceive(endpoint)),
                )?;

                // Remove from scheduler.
                match self.scheduler.remove(caller) {
                    Ok(()) | Err(KernelError::NotFound) => {}
                    Err(e) => return Err(e),
                }

                // Register as waiter.
                self.ipc.register_waiter(endpoint, caller)?;

                // Signal that the caller has been suspended.
                Err(KernelError::WouldBlock)
            }
            Err(e) => Err(e),
        }
    }

    fn create_endpoint_with_cap(
        &mut self,
        owner: ThreadId,
    ) -> Result<(EndpointId, CapabilityId), KernelError> {
        let ep_id = self.ipc.create_endpoint(owner)?;

        let cap_id = self.cap_mgr.create_capability(
            owner,
            ObjectRef::Endpoint(ep_id),
            &[CapabilityRight::Read, CapabilityRight::Write],
        )?;

        Ok((ep_id, cap_id))
    }

    fn notify_arrival(&mut self, endpoint: EndpointId) -> Result<(), KernelError> {
        self.wake_and_enqueue(endpoint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkernel_domain::ipc::{MessageHeader, MessagePayload, MAX_MESSAGE_PAYLOAD};
    use mkernel_domain::resource::ResourceLimit;
    use mkernel_domain::thread::{ThreadPriority, ThreadState};
    use mkernel_infra::{
        CapabilityManagerImpl, IpcSubsystemImpl, ResourceDomainManagerImpl, SchedulerImpl,
        ThreadManagerImpl,
    };
    use mkernel_services::infra::{IpcSubsystem, ResourceDomainManager, ThreadManager};

    fn make_message(sender: u64, endpoint: u64, label: u64) -> Message {
        Message {
            header: MessageHeader {
                sender: ThreadId(sender),
                receiver: EndpointId(endpoint),
                label,
            },
            payload: MessagePayload {
                data: [0u8; MAX_MESSAGE_PAYLOAD],
                len: 0,
            },
        }
    }

    struct TestEnv {
        ipc: alloc::boxed::Box<IpcSubsystemImpl>,
        tm: ThreadManagerImpl,
        sched: SchedulerImpl,
        cm: CapabilityManagerImpl,
        rdm: ResourceDomainManagerImpl,
    }

    impl TestEnv {
        fn new() -> Self {
            let mut sched = SchedulerImpl::new();
            sched.activate_core(CoreId(0)).unwrap();
            Self {
                ipc: alloc::boxed::Box::new(IpcSubsystemImpl::new()),
                tm: ThreadManagerImpl::new(),
                sched,
                cm: CapabilityManagerImpl::new(),
                rdm: ResourceDomainManagerImpl::new(),
            }
        }
    }

    #[test]
    fn create_endpoint_with_cap() {
        let mut env = TestEnv::new();
        let mut orch =
            IpcOrchestratorImpl::new(&mut *env.ipc, &mut env.tm, &mut env.sched, &mut env.cm);

        let (ep_id, cap_id) = orch.create_endpoint_with_cap(ThreadId(1)).unwrap();

        // Capability should grant Read + Write on the endpoint.
        drop(orch);
        assert!(env
            .cm
            .check_permission(cap_id, CapabilityRight::Read)
            .unwrap());
        assert!(env
            .cm
            .check_permission(cap_id, CapabilityRight::Write)
            .unwrap());
        let cap = env.cm.lookup_capability(cap_id).unwrap();
        assert_eq!(cap.object, ObjectRef::Endpoint(ep_id));
    }

    #[test]
    fn blocking_send_with_permission() {
        let mut env = TestEnv::new();
        let mut orch =
            IpcOrchestratorImpl::new(&mut *env.ipc, &mut env.tm, &mut env.sched, &mut env.cm);

        let (ep_id, cap_id) = orch.create_endpoint_with_cap(ThreadId(1)).unwrap();
        let msg = make_message(1, ep_id.0, 42);
        orch.blocking_send(ThreadId(1), cap_id, ep_id, msg)
            .unwrap();

        // Message should be receivable.
        drop(orch);
        let received = env.ipc.receive_message(ep_id).unwrap();
        assert_eq!(received.header.label, 42);
    }

    #[test]
    fn blocking_send_without_permission() {
        let mut env = TestEnv::new();
        // Create cap with Read only.
        let ep_id = env.ipc.create_endpoint(ThreadId(1)).unwrap();
        let cap_id = env
            .cm
            .create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(ep_id),
                &[CapabilityRight::Read],
            )
            .unwrap();

        let mut orch =
            IpcOrchestratorImpl::new(&mut *env.ipc, &mut env.tm, &mut env.sched, &mut env.cm);
        let msg = make_message(1, ep_id.0, 42);
        assert_eq!(
            orch.blocking_send(ThreadId(1), cap_id, ep_id, msg),
            Err(KernelError::PermissionDenied)
        );
    }

    #[test]
    fn blocking_receive_blocks_when_empty() {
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
        env.sched.enqueue(CoreId(0), tid).unwrap();

        let ep_id = env.ipc.create_endpoint(tid).unwrap();
        let cap_id = env
            .cm
            .create_capability(
                tid,
                ObjectRef::Endpoint(ep_id),
                &[CapabilityRight::Read, CapabilityRight::Write],
            )
            .unwrap();

        let mut orch =
            IpcOrchestratorImpl::new(&mut *env.ipc, &mut env.tm, &mut env.sched, &mut env.cm);

        // No messages available — should block.
        let result = orch.blocking_receive(tid, cap_id, ep_id, CoreId(0));
        assert_eq!(result, Err(KernelError::WouldBlock));

        // Thread should be suspended.
        drop(orch);
        assert_eq!(env.tm.get_thread_state(tid).unwrap(), ThreadState::Blocked);
    }

    #[test]
    fn send_wakes_blocked_receiver() {
        let mut env = TestEnv::new();
        let domain = env
            .rdm
            .create_domain(ResourceLimit {
                max_threads: 16,
                cpu_quota_us: 100_000,
            })
            .unwrap();
        let receiver_tid = env
            .tm
            .create_thread(domain, ThreadPriority(5), 0x1000, 0x2000)
            .unwrap();
        env.rdm.assign_thread(domain, receiver_tid).unwrap();
        env.sched.enqueue(CoreId(0), receiver_tid).unwrap();

        let ep_id = env.ipc.create_endpoint(receiver_tid).unwrap();
        let cap_id = env
            .cm
            .create_capability(
                receiver_tid,
                ObjectRef::Endpoint(ep_id),
                &[CapabilityRight::Read, CapabilityRight::Write],
            )
            .unwrap();

        // Block the receiver.
        {
            let mut orch = IpcOrchestratorImpl::new(
                &mut *env.ipc,
                &mut env.tm,
                &mut env.sched,
                &mut env.cm,
            );
            let _ = orch.blocking_receive(receiver_tid, cap_id, ep_id, CoreId(0));
        }
        assert_eq!(
            env.tm.get_thread_state(receiver_tid).unwrap(),
            ThreadState::Blocked
        );

        // Send a message — should wake the receiver.
        {
            let mut orch = IpcOrchestratorImpl::new(
                &mut *env.ipc,
                &mut env.tm,
                &mut env.sched,
                &mut env.cm,
            );
            let msg = make_message(99, ep_id.0, 7);
            orch.blocking_send(ThreadId(99), cap_id, ep_id, msg)
                .unwrap();
        }

        // Receiver should be Ready and back in the scheduler.
        assert_eq!(
            env.tm.get_thread_state(receiver_tid).unwrap(),
            ThreadState::Ready
        );
        assert_eq!(
            env.sched.dequeue_next(CoreId(0)).unwrap(),
            Some(receiver_tid)
        );
    }
}
