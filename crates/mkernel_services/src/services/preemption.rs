use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::InterruptContext;
use mkernel_domain::scheduling::CoreId;

/// Orchestrates timer-driven preemption and interrupt handling.
///
/// Composes `Timer`, `Scheduler`, `ContextSwitch`, and
/// `ResourceDomainManager` to implement the kernel's preemption hot
/// path. On each timer tick the handler:
///
/// 1. Acknowledges the timer interrupt.
/// 2. Accounts CPU time to the running thread's resource domain.
/// 3. Queries the scheduler for a preemption decision.
/// 4. Saves/restores CPU context if a thread switch is required.
///
/// This trait is mutually exclusive with other orchestration traits.
pub trait PreemptionHandler {
    /// Handle a timer tick on the given core.
    ///
    /// This is the main preemption entry point called from the
    /// interrupt vector. It performs the full acknowledge → account →
    /// schedule → context-switch sequence.
    fn handle_timer_tick(&mut self, core_id: CoreId) -> Result<(), KernelError>;

    /// Generic interrupt dispatch entry point.
    ///
    /// Routes the interrupt to the appropriate handler based on the
    /// vector in `context`. Timer interrupts are forwarded to
    /// `handle_timer_tick`; other vectors are handled according to
    /// their registered handlers.
    fn handle_interrupt(&mut self, context: InterruptContext) -> Result<(), KernelError>;
}
