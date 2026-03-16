use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::TimerTick;
use mkernel_domain::scheduling::CoreId;

/// Hardware abstraction for platform timer devices.
///
/// Provides monotonic tick counting and deadline-based interrupt
/// generation. Each core may have its own timer. This trait does
/// **not** interact with the scheduler; the services layer connects
/// timer interrupts to scheduling decisions.
pub trait Timer {
    /// Initialize the timer hardware for a specific core.
    fn init(&mut self, core_id: CoreId) -> Result<(), KernelError>;

    /// Set a deadline (in ticks) after which a timer interrupt will fire.
    fn set_deadline(&mut self, core_id: CoreId, deadline: TimerTick) -> Result<(), KernelError>;

    /// Read the current monotonic tick count.
    fn current_tick(&self) -> Result<TimerTick, KernelError>;

    /// Acknowledge a timer interrupt, clearing the pending status.
    fn acknowledge_interrupt(&mut self, core_id: CoreId) -> Result<(), KernelError>;
}
