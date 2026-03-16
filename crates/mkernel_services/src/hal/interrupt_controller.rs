use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::InterruptVector;

/// Hardware abstraction for the platform interrupt controller.
///
/// Manages enabling, disabling, acknowledging, and prioritising
/// hardware interrupt vectors. This trait does **not** handle what
/// happens in response to an interrupt — that logic belongs in the
/// services layer.
pub trait InterruptController {
    /// Enable a specific interrupt vector.
    fn enable_interrupt(&mut self, vector: InterruptVector) -> Result<(), KernelError>;

    /// Disable (mask) a specific interrupt vector.
    fn disable_interrupt(&mut self, vector: InterruptVector) -> Result<(), KernelError>;

    /// Acknowledge an interrupt, signalling to the hardware that
    /// processing has begun.
    fn acknowledge(&mut self, vector: InterruptVector) -> Result<(), KernelError>;

    /// Set the priority level for an interrupt vector.
    ///
    /// Lower values indicate higher priority. The exact range is
    /// platform-dependent.
    fn set_priority(&mut self, vector: InterruptVector, priority: u8)
        -> Result<(), KernelError>;
}
