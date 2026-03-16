use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::ContextFrame;
use mkernel_domain::thread::ThreadId;

/// Hardware abstraction for CPU context saving and restoring.
///
/// Encapsulates the platform-specific register save/restore sequences
/// required during thread switches. This trait does **not** decide
/// which thread to switch to — that decision is made by the scheduler
/// and orchestrated by the services layer.
pub trait ContextSwitch {
    /// Save the current CPU context for the specified thread.
    fn save_context(&mut self, thread_id: ThreadId) -> Result<ContextFrame, KernelError>;

    /// Restore a previously saved CPU context, resuming execution
    /// of the specified thread.
    fn restore_context(
        &mut self,
        thread_id: ThreadId,
        frame: &ContextFrame,
    ) -> Result<(), KernelError>;

    /// Initialize a fresh context frame for a new thread, setting up
    /// the entry point and stack pointer.
    fn init_context(
        &mut self,
        thread_id: ThreadId,
        entry_point: usize,
        stack_pointer: usize,
    ) -> Result<ContextFrame, KernelError>;
}
