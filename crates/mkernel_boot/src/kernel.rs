use mkernel_domain::capability::{CapabilityId, CapabilityRight};
use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::{ContextFrame, TimerTick};
use mkernel_domain::ipc::{EndpointId, Message};
use mkernel_domain::memory::{MemoryPermissions, MemoryRegion, VirtualAddress};
use mkernel_domain::resource::{BudgetStatus, DomainId, ResourceLimit, ResourceUsage};
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::{Thread, ThreadId, ThreadPriority};

use mkernel_hal::{ContextSwitchImpl, InterruptControllerImpl, MemoryMappingImpl, TimerImpl};
use mkernel_infra::{
    CapabilityManagerImpl, IpcSubsystemImpl, MemoryManagerImpl, ResourceDomainManagerImpl,
    SchedulerImpl, ThreadManagerImpl,
};
use mkernel_kernel::{
    IpcOrchestratorImpl, MemoryOrchestratorImpl, PreemptionHandlerImpl,
    ResourceEnforcementImpl, ThreadLifecycleImpl,
};
use mkernel_services::hal::{InterruptController, Timer};
use mkernel_services::infra::{CapabilityManager, ResourceDomainManager, Scheduler, ThreadManager};
use mkernel_services::services::{
    IpcOrchestrator, MemoryOrchestrator, PreemptionHandler, ResourceEnforcement, ThreadLifecycle,
};

/// Result of a single tick on one core.
#[allow(dead_code)]
pub struct TickResult {
    pub core_id: CoreId,
    pub prev_thread: Option<ThreadId>,
    pub current_thread: Option<ThreadId>,
    pub preempted: bool,
    pub budget_status: Option<(DomainId, BudgetStatus)>,
}

/// The unified kernel struct — composition root.
///
/// Owns all 10 subsystem instances. Orchestrators are constructed
/// ephemerally inside dispatch methods to satisfy the borrow checker.
#[allow(dead_code)]
pub struct Kernel {
    // Infra subsystems
    pub thread_mgr: ThreadManagerImpl,
    pub scheduler: SchedulerImpl,
    pub cap_mgr: CapabilityManagerImpl,
    pub ipc: Box<IpcSubsystemImpl>,
    pub res_mgr: ResourceDomainManagerImpl,
    pub mem_mgr: MemoryManagerImpl,

    // HAL subsystems
    pub timer: TimerImpl,
    pub ctx_switch: ContextSwitchImpl,
    pub mem_map: MemoryMappingImpl,
    pub int_ctrl: InterruptControllerImpl,

    // Configuration
    pub num_cores: u32,
}

#[allow(dead_code)]
impl Kernel {
    /// Create and initialize a new kernel with the given number of cores.
    pub fn new(num_cores: u32) -> Self {
        let mut timer = TimerImpl::new();
        let mut scheduler = SchedulerImpl::new();
        let mut int_ctrl = InterruptControllerImpl::new();

        // Initialize each core.
        for i in 0..num_cores {
            let core = CoreId(i);
            timer.init(core).unwrap();
            timer.set_deadline(core, TimerTick(1)).unwrap();
            scheduler.activate_core(core).unwrap();
        }

        // Enable the timer interrupt vector.
        use mkernel_domain::hal_types::InterruptVector;
        int_ctrl
            .enable_interrupt(InterruptVector(32))
            .unwrap();

        Kernel {
            thread_mgr: ThreadManagerImpl::new(),
            scheduler,
            cap_mgr: CapabilityManagerImpl::new(),
            ipc: Box::new(IpcSubsystemImpl::new()),
            res_mgr: ResourceDomainManagerImpl::new(),
            mem_mgr: MemoryManagerImpl::new(),
            timer,
            ctx_switch: ContextSwitchImpl::new(),
            mem_map: MemoryMappingImpl::new(),
            int_ctrl,
            num_cores,
        }
    }

    // ── Dispatch methods ─────────────────────────────────────────

    /// Spawn a thread using the ThreadLifecycle orchestrator.
    pub fn spawn_thread(
        &mut self,
        domain: DomainId,
        priority: ThreadPriority,
        entry: usize,
        stack: usize,
        core: CoreId,
    ) -> Result<(ThreadId, ContextFrame), KernelError> {
        let mut lc = ThreadLifecycleImpl::new(
            &mut self.thread_mgr,
            &mut self.res_mgr,
            &mut self.ctx_switch,
            &mut self.scheduler,
        );
        lc.spawn_thread(domain, priority, entry, stack, core)
    }

    /// Kill a thread using the ThreadLifecycle orchestrator.
    pub fn kill_thread(&mut self, tid: ThreadId) -> Result<(), KernelError> {
        let mut lc = ThreadLifecycleImpl::new(
            &mut self.thread_mgr,
            &mut self.res_mgr,
            &mut self.ctx_switch,
            &mut self.scheduler,
        );
        lc.kill_thread(tid)
    }

    /// Create a resource domain.
    pub fn create_domain(
        &mut self,
        max_threads: u32,
        cpu_quota_us: u64,
    ) -> Result<DomainId, KernelError> {
        self.res_mgr.create_domain(ResourceLimit {
            max_threads,
            cpu_quota_us,
        })
    }

    /// Destroy a resource domain (must have no threads).
    pub fn destroy_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        self.res_mgr.destroy_domain(domain_id)
    }

    /// Create an IPC endpoint with capability using the IpcOrchestrator.
    pub fn create_endpoint(
        &mut self,
        owner: ThreadId,
    ) -> Result<(EndpointId, CapabilityId), KernelError> {
        let mut orch = IpcOrchestratorImpl::new(
            &mut *self.ipc,
            &mut self.thread_mgr,
            &mut self.scheduler,
            &mut self.cap_mgr,
        );
        orch.create_endpoint_with_cap(owner)
    }

    /// Send a message using the IpcOrchestrator.
    pub fn send_message(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        message: Message,
    ) -> Result<(), KernelError> {
        let mut orch = IpcOrchestratorImpl::new(
            &mut *self.ipc,
            &mut self.thread_mgr,
            &mut self.scheduler,
            &mut self.cap_mgr,
        );
        orch.blocking_send(caller, cap_id, endpoint, message)
    }

    /// Receive a message using the IpcOrchestrator.
    pub fn receive_message(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        core_id: CoreId,
    ) -> Result<Message, KernelError> {
        let mut orch = IpcOrchestratorImpl::new(
            &mut *self.ipc,
            &mut self.thread_mgr,
            &mut self.scheduler,
            &mut self.cap_mgr,
        );
        orch.blocking_receive(caller, cap_id, endpoint, core_id)
    }

    /// Grant a capability to another thread.
    ///
    /// The source capability must have the `Grant` right.
    /// Creates a new cap with the same rights, owned by `target_thread`.
    pub fn grant_capability(
        &mut self,
        source_cap: CapabilityId,
        target_thread: ThreadId,
    ) -> Result<CapabilityId, KernelError> {
        self.cap_mgr.grant_capability(source_cap, target_thread)
    }

    /// Create a capability with specific rights (for granting subsets).
    pub fn create_capability(
        &mut self,
        owner: ThreadId,
        object: mkernel_domain::capability::ObjectRef,
        rights: &[CapabilityRight],
    ) -> Result<CapabilityId, KernelError> {
        self.cap_mgr.create_capability(owner, object, rights)
    }

    /// Allocate and map memory using the MemoryOrchestrator.
    pub fn allocate_memory(
        &mut self,
        domain: DomainId,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<MemoryRegion, KernelError> {
        let mut orch = MemoryOrchestratorImpl::new(&mut self.mem_mgr, &mut self.mem_map);
        orch.allocate_and_map(domain, size, permissions)
    }

    /// Free memory using the MemoryOrchestrator.
    pub fn free_memory(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
    ) -> Result<(), KernelError> {
        let mut orch = MemoryOrchestratorImpl::new(&mut self.mem_mgr, &mut self.mem_map);
        orch.unmap_and_free(virt_addr, size)
    }

    /// Update memory permissions.
    pub fn update_memory_permissions(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        let mut orch = MemoryOrchestratorImpl::new(&mut self.mem_mgr, &mut self.mem_map);
        orch.update_permissions(virt_addr, size, permissions)
    }

    // ── Tick engine ──────────────────────────────────────────────

    /// Execute one full time quantum for a single core.
    ///
    /// 1. Advance the global timer
    /// 2. Run the preemption handler (accounts CPU time internally)
    /// 3. Check budget status for the current thread's domain
    /// 4. Re-arm the timer deadline
    ///
    /// Note: `handle_timer_tick` already calls `res_mgr.record_cpu_time`
    /// internally (TICK_US=1000), so we do NOT call `account_tick` again
    /// to avoid double-counting.
    pub fn tick(&mut self, core_id: CoreId) -> Result<TickResult, KernelError> {
        // Record the thread running before the tick.
        let prev_thread = self.scheduler.get_current_thread(core_id)?;

        // 1. Advance global timer (fires pending interrupts on deadline).
        self.timer.advance_tick();

        // 2. Run preemption handler.
        {
            let mut ph = PreemptionHandlerImpl::new(
                &mut self.timer,
                &mut self.scheduler,
                &mut self.ctx_switch,
                &mut self.res_mgr,
                &self.thread_mgr,
            );
            ph.handle_timer_tick(core_id)?;
        }

        // 3. Get current thread after the tick.
        let current_thread = self.scheduler.get_current_thread(core_id)?;
        let preempted = prev_thread != current_thread && prev_thread.is_some() && current_thread.is_some();

        // 4. Check budget for the current thread's domain.
        let budget_status = if let Some(tid) = current_thread {
            let thread = self.thread_mgr.get_thread(tid)?;
            let status = self.res_mgr.check_budget(thread.domain_id)?;
            Some((thread.domain_id, status))
        } else {
            None
        };

        // 5. Re-arm timer.
        let current_tick = self.timer.current_tick()?;
        self.timer
            .set_deadline(core_id, TimerTick(current_tick.0 + 1))?;

        Ok(TickResult {
            core_id,
            prev_thread,
            current_thread,
            preempted,
            budget_status,
        })
    }

    /// Throttle a domain — remove all its threads from scheduler queues.
    pub fn throttle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let mut enf = ResourceEnforcementImpl::new(
            &mut self.res_mgr,
            &mut self.scheduler,
            &self.thread_mgr,
        );
        enf.throttle_domain(domain_id)
    }

    /// Unthrottle a domain — reset usage, re-enqueue threads.
    pub fn unthrottle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let mut enf = ResourceEnforcementImpl::new(
            &mut self.res_mgr,
            &mut self.scheduler,
            &self.thread_mgr,
        );
        enf.unthrottle_domain(domain_id)
    }

    // ── Query / introspection ────────────────────────────────────

    /// Get thread information.
    pub fn get_thread(&self, tid: ThreadId) -> Result<Thread, KernelError> {
        self.thread_mgr.get_thread(tid)
    }

    /// Get the current thread running on a core.
    pub fn get_current_thread(
        &self,
        core_id: CoreId,
    ) -> Result<Option<ThreadId>, KernelError> {
        self.scheduler.get_current_thread(core_id)
    }

    /// Get domain resource usage.
    pub fn get_domain_usage(
        &self,
        domain_id: DomainId,
    ) -> Result<ResourceUsage, KernelError> {
        self.res_mgr.get_usage(domain_id)
    }

    /// Get the current timer tick.
    pub fn current_tick(&self) -> Result<TimerTick, KernelError> {
        self.timer.current_tick()
    }
}
