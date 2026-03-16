#![allow(dead_code)]

extern crate alloc;

use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::ContextFrame;
use mkernel_domain::ipc::{EndpointId, Message, MessageHeader, MessagePayload, MAX_MESSAGE_PAYLOAD};
use mkernel_domain::memory::MemoryPermissions;
use mkernel_domain::resource::{DomainId, ResourceLimit};
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{ThreadId, ThreadPriority};
use mkernel_domain::capability::CapabilityId;

use mkernel_hal::{ContextSwitchImpl, InterruptControllerImpl, MemoryMappingImpl, TimerImpl};
use mkernel_infra::{
    CapabilityManagerImpl, IpcSubsystemImpl, MemoryManagerImpl, ResourceDomainManagerImpl,
    SchedulerImpl, ThreadManagerImpl,
};

use mkernel_kernel::{
    IpcOrchestratorImpl, MemoryOrchestratorImpl, PreemptionHandlerImpl,
    ResourceEnforcementImpl, ThreadLifecycleImpl,
};

use mkernel_services::hal::Timer;
use mkernel_services::infra::{
    ResourceDomainManager, Scheduler,
};
use mkernel_services::services::{
    IpcOrchestrator, MemoryOrchestrator, PreemptionHandler, ResourceEnforcement, ThreadLifecycle,
};

use mkernel_domain::hal_types::TimerTick;

/// Shared test kernel environment holding all 10 concrete implementations.
///
/// Orchestrators are constructed ephemerally in scoped blocks via helper methods.
/// `IpcSubsystemImpl` is boxed to avoid ~576KB stack allocation.
pub struct TestKernelEnv {
    pub tm: ThreadManagerImpl,
    pub sched: SchedulerImpl,
    pub cm: CapabilityManagerImpl,
    pub ipc: alloc::boxed::Box<IpcSubsystemImpl>,
    pub rdm: ResourceDomainManagerImpl,
    pub mm: MemoryManagerImpl,
    pub timer: TimerImpl,
    pub cs: ContextSwitchImpl,
    pub mem_map: MemoryMappingImpl,
    pub ic: InterruptControllerImpl,
}

impl TestKernelEnv {
    /// Create a new test environment with core 0 activated.
    pub fn new() -> Self {
        let mut timer = TimerImpl::new();
        timer.init(CoreId(0)).unwrap();
        timer.set_deadline(CoreId(0), TimerTick(1)).unwrap();

        let mut sched = SchedulerImpl::new();
        sched.activate_core(CoreId(0)).unwrap();

        Self {
            tm: ThreadManagerImpl::new(),
            sched,
            cm: CapabilityManagerImpl::new(),
            ipc: alloc::boxed::Box::new(IpcSubsystemImpl::new()),
            rdm: ResourceDomainManagerImpl::new(),
            mm: MemoryManagerImpl::new(),
            timer,
            cs: ContextSwitchImpl::new(),
            mem_map: MemoryMappingImpl::new(),
            ic: InterruptControllerImpl::new(),
        }
    }

    /// Activate an additional core (timer + scheduler).
    pub fn activate_core(&mut self, core_id: CoreId) {
        self.timer.init(core_id).unwrap();
        self.timer.set_deadline(core_id, TimerTick(1)).unwrap();
        self.sched.activate_core(core_id).unwrap();
    }

    /// Create a resource domain with the given limits.
    pub fn create_domain(&mut self, max_threads: u32, cpu_quota_us: u64) -> DomainId {
        self.rdm
            .create_domain(ResourceLimit {
                max_threads,
                cpu_quota_us,
            })
            .unwrap()
    }

    /// Spawn a thread using the ThreadLifecycle orchestrator.
    /// Constructs the orchestrator, calls spawn_thread, and drops it.
    pub fn spawn(
        &mut self,
        domain: DomainId,
        priority: ThreadPriority,
        entry: usize,
        stack: usize,
        core: CoreId,
    ) -> Result<(ThreadId, ContextFrame), KernelError> {
        let mut lc = ThreadLifecycleImpl::new(
            &mut self.tm,
            &mut self.rdm,
            &mut self.cs,
            &mut self.sched,
        );
        lc.spawn_thread(domain, priority, entry, stack, core)
    }

    /// Create an IPC endpoint with a capability using the IpcOrchestrator.
    pub fn create_endpoint(&mut self, owner: ThreadId) -> (EndpointId, CapabilityId) {
        let mut orch = IpcOrchestratorImpl::new(
            &mut *self.ipc,
            &mut self.tm,
            &mut self.sched,
            &mut self.cm,
        );
        orch.create_endpoint_with_cap(owner).unwrap()
    }

    /// Kill a thread using the ThreadLifecycle orchestrator.
    pub fn kill(&mut self, thread_id: ThreadId) -> Result<(), KernelError> {
        let mut lc = ThreadLifecycleImpl::new(
            &mut self.tm,
            &mut self.rdm,
            &mut self.cs,
            &mut self.sched,
        );
        lc.kill_thread(thread_id)
    }

    /// Perform a timer tick on a core using the PreemptionHandler.
    pub fn tick(&mut self, core_id: CoreId) -> Result<(), KernelError> {
        let mut ph = PreemptionHandlerImpl::new(
            &mut self.timer,
            &mut self.sched,
            &mut self.cs,
            &mut self.rdm,
            &self.tm,
        );
        ph.handle_timer_tick(core_id)
    }

    /// Make a thread the current thread on a core by dequeuing it.
    pub fn make_current(&mut self, core_id: CoreId) -> Option<ThreadId> {
        self.sched.dequeue_next(core_id).unwrap()
    }

    /// Blocking send using the IpcOrchestrator.
    pub fn blocking_send(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        message: Message,
    ) -> Result<(), KernelError> {
        let mut orch = IpcOrchestratorImpl::new(
            &mut *self.ipc,
            &mut self.tm,
            &mut self.sched,
            &mut self.cm,
        );
        orch.blocking_send(caller, cap_id, endpoint, message)
    }

    /// Blocking receive using the IpcOrchestrator.
    pub fn blocking_receive(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        core_id: CoreId,
    ) -> Result<Message, KernelError> {
        let mut orch = IpcOrchestratorImpl::new(
            &mut *self.ipc,
            &mut self.tm,
            &mut self.sched,
            &mut self.cm,
        );
        orch.blocking_receive(caller, cap_id, endpoint, core_id)
    }

    /// Account a tick to a thread's domain using ResourceEnforcement.
    pub fn account_tick(
        &mut self,
        core_id: CoreId,
        current_thread: ThreadId,
        delta_us: u64,
    ) -> Result<mkernel_domain::resource::BudgetStatus, KernelError> {
        let mut enf = ResourceEnforcementImpl::new(
            &mut self.rdm,
            &mut self.sched,
            &self.tm,
        );
        enf.account_tick(core_id, current_thread, delta_us)
    }

    /// Throttle a domain using ResourceEnforcement.
    pub fn throttle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let mut enf = ResourceEnforcementImpl::new(
            &mut self.rdm,
            &mut self.sched,
            &self.tm,
        );
        enf.throttle_domain(domain_id)
    }

    /// Unthrottle a domain using ResourceEnforcement.
    pub fn unthrottle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let mut enf = ResourceEnforcementImpl::new(
            &mut self.rdm,
            &mut self.sched,
            &self.tm,
        );
        enf.unthrottle_domain(domain_id)
    }

    /// Allocate and map memory using MemoryOrchestrator.
    pub fn allocate_and_map(
        &mut self,
        domain_id: DomainId,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<mkernel_domain::memory::MemoryRegion, KernelError> {
        let mut orch = MemoryOrchestratorImpl::new(&mut self.mm, &mut self.mem_map);
        orch.allocate_and_map(domain_id, size, permissions)
    }

    /// Unmap and free memory using MemoryOrchestrator.
    pub fn unmap_and_free(
        &mut self,
        virt_addr: mkernel_domain::memory::VirtualAddress,
        size: usize,
    ) -> Result<(), KernelError> {
        let mut orch = MemoryOrchestratorImpl::new(&mut self.mm, &mut self.mem_map);
        orch.unmap_and_free(virt_addr, size)
    }

    /// Update memory permissions using MemoryOrchestrator.
    pub fn update_permissions(
        &mut self,
        virt_addr: mkernel_domain::memory::VirtualAddress,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        let mut orch = MemoryOrchestratorImpl::new(&mut self.mm, &mut self.mem_map);
        orch.update_permissions(virt_addr, size, permissions)
    }
}

/// Create a test message with the given sender, endpoint, and label.
pub fn make_message(sender: u64, endpoint: u64, label: u64) -> Message {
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

/// Create a test message with custom payload data.
pub fn make_message_with_payload(sender: u64, endpoint: u64, label: u64, payload_bytes: &[u8]) -> Message {
    let mut data = [0u8; MAX_MESSAGE_PAYLOAD];
    let len = payload_bytes.len().min(MAX_MESSAGE_PAYLOAD);
    data[..len].copy_from_slice(&payload_bytes[..len]);
    Message {
        header: MessageHeader {
            sender: ThreadId(sender),
            receiver: EndpointId(endpoint),
            label,
        },
        payload: MessagePayload { data, len },
    }
}

/// Read-write memory permissions shorthand.
pub fn rw() -> MemoryPermissions {
    MemoryPermissions {
        read: true,
        write: true,
        execute: false,
    }
}

/// Read-only memory permissions shorthand.
pub fn ro() -> MemoryPermissions {
    MemoryPermissions {
        read: true,
        write: false,
        execute: false,
    }
}
