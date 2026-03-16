/// BareKernel — composition root for bare-metal execution.
///
/// Mirrors `mkernel_boot::Kernel` but avoids `Box` by placing the
/// IpcSubsystemImpl in a static. All other subsystem instances are
/// owned inline.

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

// ── Static IPC subsystem (too large for stack, ~87.5KB) ─────────
// Placed in BSS and zero-initialized (Option<T> as None = all zeros).
// We only need to set next_id = 1 after BSS zeroing.

static mut IPC_SUBSYSTEM: IpcSubsystemImpl = IpcSubsystemImpl::new_zeroed();

/// Result of a single tick on one core.
#[allow(dead_code)]
pub struct TickResult {
    pub core_id: CoreId,
    pub prev_thread: Option<ThreadId>,
    pub current_thread: Option<ThreadId>,
    pub preempted: bool,
    pub budget_status: Option<(DomainId, BudgetStatus)>,
}

/// The bare-metal kernel struct.
///
/// Owns all subsystem instances except IPC (which is in a static).
#[allow(dead_code)]
pub struct BareKernel {
    pub thread_mgr: ThreadManagerImpl,
    pub scheduler: SchedulerImpl,
    pub cap_mgr: CapabilityManagerImpl,
    pub res_mgr: ResourceDomainManagerImpl,
    pub mem_mgr: MemoryManagerImpl,

    pub timer: TimerImpl,
    pub ctx_switch: ContextSwitchImpl,
    pub mem_map: MemoryMappingImpl,
    pub int_ctrl: InterruptControllerImpl,

    pub num_cores: u32,
}

impl BareKernel {
    /// Create a zeroed/default kernel for use in static initialization.
    pub const fn new_zeroed() -> Self {
        Self {
            thread_mgr: ThreadManagerImpl::new(),
            scheduler: SchedulerImpl::new(),
            cap_mgr: CapabilityManagerImpl::new(),
            res_mgr: ResourceDomainManagerImpl::new(),
            mem_mgr: MemoryManagerImpl::new(),
            timer: TimerImpl::new(),
            ctx_switch: ContextSwitchImpl::new(),
            mem_map: MemoryMappingImpl::new(),
            int_ctrl: InterruptControllerImpl::new(),
            num_cores: 0,
        }
    }
}

/// Global kernel instance. Zero-initialized in BSS, populated field-by-field
/// during `init_kernel` to avoid creating a large temporary on the stack.
static mut KERNEL: BareKernel = BareKernel::new_zeroed();

/// Get a mutable reference to the global kernel.
///
/// # Safety
/// Must only be called after `init_kernel()` and from a single execution context
/// (or with interrupts disabled in SMP).
pub unsafe fn kernel() -> &'static mut BareKernel {
    &mut *(&raw mut KERNEL)
}

/// Initialize the global kernel and IPC subsystem.
///
/// # Safety
/// Must be called exactly once during boot.
pub unsafe fn init_kernel(num_cores: u32) {
    // Activate static IPC subsystem (already zero-initialized in BSS)
    (*(&raw mut IPC_SUBSYSTEM)).activate();

    // KERNEL is already constructed via `new_zeroed()` (const init).
    // We just need to configure cores and set num_cores.
    let k = &mut *(&raw mut KERNEL);
    k.num_cores = num_cores;

    for i in 0..num_cores {
        let core = CoreId(i);
        k.timer.init(core).unwrap();
        k.timer.set_deadline(core, TimerTick(1)).unwrap();
        k.scheduler.activate_core(core).unwrap();
    }

    use mkernel_domain::hal_types::InterruptVector;
    k.int_ctrl.enable_interrupt(InterruptVector(32)).unwrap();
}

/// Get a mutable reference to the static IPC subsystem.
unsafe fn ipc() -> &'static mut IpcSubsystemImpl {
    &mut *(&raw mut IPC_SUBSYSTEM)
}

#[allow(dead_code)]
impl BareKernel {
    // ── Dispatch methods ─────────────────────────────────────────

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

    pub fn kill_thread(&mut self, tid: ThreadId) -> Result<(), KernelError> {
        let mut lc = ThreadLifecycleImpl::new(
            &mut self.thread_mgr,
            &mut self.res_mgr,
            &mut self.ctx_switch,
            &mut self.scheduler,
        );
        lc.kill_thread(tid)
    }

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

    pub fn destroy_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        self.res_mgr.destroy_domain(domain_id)
    }

    pub fn create_endpoint(
        &mut self,
        owner: ThreadId,
    ) -> Result<(EndpointId, CapabilityId), KernelError> {
        let mut orch = IpcOrchestratorImpl::new(
            unsafe { ipc() },
            &mut self.thread_mgr,
            &mut self.scheduler,
            &mut self.cap_mgr,
        );
        orch.create_endpoint_with_cap(owner)
    }

    pub fn send_message(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        message: Message,
    ) -> Result<(), KernelError> {
        let mut orch = IpcOrchestratorImpl::new(
            unsafe { ipc() },
            &mut self.thread_mgr,
            &mut self.scheduler,
            &mut self.cap_mgr,
        );
        orch.blocking_send(caller, cap_id, endpoint, message)
    }

    pub fn receive_message(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        core_id: CoreId,
    ) -> Result<Message, KernelError> {
        let mut orch = IpcOrchestratorImpl::new(
            unsafe { ipc() },
            &mut self.thread_mgr,
            &mut self.scheduler,
            &mut self.cap_mgr,
        );
        orch.blocking_receive(caller, cap_id, endpoint, core_id)
    }

    pub fn grant_capability(
        &mut self,
        source_cap: CapabilityId,
        target_thread: ThreadId,
    ) -> Result<CapabilityId, KernelError> {
        self.cap_mgr.grant_capability(source_cap, target_thread)
    }

    pub fn create_capability(
        &mut self,
        owner: ThreadId,
        object: mkernel_domain::capability::ObjectRef,
        rights: &[CapabilityRight],
    ) -> Result<CapabilityId, KernelError> {
        self.cap_mgr.create_capability(owner, object, rights)
    }

    pub fn allocate_memory(
        &mut self,
        domain: DomainId,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<MemoryRegion, KernelError> {
        let mut orch = MemoryOrchestratorImpl::new(&mut self.mem_mgr, &mut self.mem_map);
        orch.allocate_and_map(domain, size, permissions)
    }

    pub fn free_memory(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
    ) -> Result<(), KernelError> {
        let mut orch = MemoryOrchestratorImpl::new(&mut self.mem_mgr, &mut self.mem_map);
        orch.unmap_and_free(virt_addr, size)
    }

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

    pub fn tick(&mut self, core_id: CoreId) -> Result<TickResult, KernelError> {
        let prev_thread = self.scheduler.get_current_thread(core_id)?;

        self.timer.advance_tick();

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

        let current_thread = self.scheduler.get_current_thread(core_id)?;
        let preempted =
            prev_thread != current_thread && prev_thread.is_some() && current_thread.is_some();

        let budget_status = if let Some(tid) = current_thread {
            let thread = self.thread_mgr.get_thread(tid)?;
            let status = self.res_mgr.check_budget(thread.domain_id)?;
            Some((thread.domain_id, status))
        } else {
            None
        };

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

    pub fn throttle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let mut enf = ResourceEnforcementImpl::new(
            &mut self.res_mgr,
            &mut self.scheduler,
            &self.thread_mgr,
        );
        enf.throttle_domain(domain_id)
    }

    pub fn unthrottle_domain(&mut self, domain_id: DomainId) -> Result<(), KernelError> {
        let mut enf = ResourceEnforcementImpl::new(
            &mut self.res_mgr,
            &mut self.scheduler,
            &self.thread_mgr,
        );
        enf.unthrottle_domain(domain_id)
    }

    // ── Query / introspection ────────────────────────────────────

    pub fn get_thread(&self, tid: ThreadId) -> Result<Thread, KernelError> {
        self.thread_mgr.get_thread(tid)
    }

    pub fn get_current_thread(
        &self,
        core_id: CoreId,
    ) -> Result<Option<ThreadId>, KernelError> {
        self.scheduler.get_current_thread(core_id)
    }

    pub fn get_domain_usage(
        &self,
        domain_id: DomainId,
    ) -> Result<ResourceUsage, KernelError> {
        self.res_mgr.get_usage(domain_id)
    }

    pub fn current_tick(&self) -> Result<TimerTick, KernelError> {
        self.timer.current_tick()
    }
}

// ── Timer tick dispatch (called from ISR) ────────────────────────

/// Called from the timer ISR to dispatch a kernel tick.
///
/// # Safety
/// Must only be called from the timer interrupt handler after kernel init.
pub unsafe fn handle_timer_tick(tick: u64) {
    let k = kernel();
    let core_id = CoreId(0); // Stage 1-4: single core (BSP)

    match k.tick(core_id) {
        Ok(result) => {
            if result.preempted {
                if let (Some(from), Some(to)) = (result.prev_thread, result.current_thread) {
                    crate::serial_println!(
                        "[tick {:04}] [core 0] Preempted: T{} -> T{}",
                        tick, from.0, to.0
                    );
                }
            } else if let Some(tid) = result.current_thread {
                // Only log every 1000 ticks to avoid flooding serial
                if tick % 1000 == 0 {
                    crate::serial_println!(
                        "[tick {:04}] [core 0] T{} running",
                        tick, tid.0
                    );
                }
            }

            // Check budget
            if let Some((dom_id, BudgetStatus::Exceeded)) = result.budget_status {
                crate::serial_println!(
                    "[tick {:04}] Budget exceeded: domain {}",
                    tick, dom_id.0
                );
                let _ = k.throttle_domain(dom_id);
            }
        }
        Err(_e) => {
            // Silently continue — scheduler may be empty
        }
    }
}
