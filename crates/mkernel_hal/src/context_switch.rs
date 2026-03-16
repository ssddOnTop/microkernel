use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::{ContextFrame, NUM_GENERAL_REGISTERS};
use mkernel_domain::thread::ThreadId;
use mkernel_services::hal::ContextSwitch;

/// Maximum number of threads with saved context frames.
const MAX_CONTEXTS: usize = 256;

/// A stored context keyed by thread ID.
#[derive(Debug, Clone, Copy)]
struct ContextEntry {
    thread_id: ThreadId,
    frame: ContextFrame,
}

/// Slot in the context store.
type ContextSlot = Option<ContextEntry>;

/// Simulated context switch implementation for development and testing.
///
/// In a real kernel, `save_context` and `restore_context` would execute
/// platform-specific assembly to read/write CPU registers. Here we store
/// `ContextFrame` values in a table keyed by `ThreadId`.
pub struct ContextSwitchImpl {
    contexts: [ContextSlot; MAX_CONTEXTS],
}

impl ContextSwitchImpl {
    /// Create a new, empty context store.
    pub const fn new() -> Self {
        Self {
            contexts: [None; MAX_CONTEXTS],
        }
    }

    fn find_slot(&self, thread_id: ThreadId) -> Option<usize> {
        self.contexts
            .iter()
            .position(|slot| matches!(slot, Some(e) if e.thread_id == thread_id))
    }

    fn find_free_slot(&self) -> Option<usize> {
        self.contexts.iter().position(|slot| slot.is_none())
    }
}

impl ContextSwitch for ContextSwitchImpl {
    fn save_context(&mut self, thread_id: ThreadId) -> Result<ContextFrame, KernelError> {
        let idx = self
            .find_slot(thread_id)
            .ok_or(KernelError::InvalidThread)?;
        Ok(self.contexts[idx].unwrap().frame)
    }

    fn restore_context(
        &mut self,
        thread_id: ThreadId,
        frame: &ContextFrame,
    ) -> Result<(), KernelError> {
        if let Some(idx) = self.find_slot(thread_id) {
            self.contexts[idx].as_mut().unwrap().frame = *frame;
        } else {
            // Create a new entry for this thread.
            let idx = self
                .find_free_slot()
                .ok_or(KernelError::ResourceExhausted)?;
            self.contexts[idx] = Some(ContextEntry {
                thread_id,
                frame: *frame,
            });
        }
        Ok(())
    }

    fn init_context(
        &mut self,
        thread_id: ThreadId,
        entry_point: usize,
        stack_pointer: usize,
    ) -> Result<ContextFrame, KernelError> {
        let frame = ContextFrame {
            program_counter: entry_point,
            stack_pointer,
            flags: 0,
            general_registers: [0usize; NUM_GENERAL_REGISTERS],
        };

        // Store the initial frame.
        if let Some(idx) = self.find_slot(thread_id) {
            // Overwrite existing context.
            self.contexts[idx].as_mut().unwrap().frame = frame;
        } else {
            let idx = self
                .find_free_slot()
                .ok_or(KernelError::ResourceExhausted)?;
            self.contexts[idx] = Some(ContextEntry { thread_id, frame });
        }

        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_and_save_context() {
        let mut ctx = ContextSwitchImpl::new();
        let frame = ctx.init_context(ThreadId(1), 0x1000, 0x2000).unwrap();
        assert_eq!(frame.program_counter, 0x1000);
        assert_eq!(frame.stack_pointer, 0x2000);
        assert_eq!(frame.flags, 0);

        let saved = ctx.save_context(ThreadId(1)).unwrap();
        assert_eq!(saved, frame);
    }

    #[test]
    fn restore_overwrites() {
        let mut ctx = ContextSwitchImpl::new();
        ctx.init_context(ThreadId(1), 0x1000, 0x2000).unwrap();

        let new_frame = ContextFrame {
            program_counter: 0x3000,
            stack_pointer: 0x4000,
            flags: 0x42,
            general_registers: [0; NUM_GENERAL_REGISTERS],
        };
        ctx.restore_context(ThreadId(1), &new_frame).unwrap();

        let saved = ctx.save_context(ThreadId(1)).unwrap();
        assert_eq!(saved.program_counter, 0x3000);
        assert_eq!(saved.flags, 0x42);
    }

    #[test]
    fn save_without_init_fails() {
        let mut ctx = ContextSwitchImpl::new();
        assert_eq!(
            ctx.save_context(ThreadId(1)),
            Err(KernelError::InvalidThread)
        );
    }

    #[test]
    fn restore_to_new_thread_creates_entry() {
        let mut ctx = ContextSwitchImpl::new();
        let frame = ContextFrame {
            program_counter: 0x5000,
            stack_pointer: 0x6000,
            flags: 0,
            general_registers: [0; NUM_GENERAL_REGISTERS],
        };
        ctx.restore_context(ThreadId(99), &frame).unwrap();
        let saved = ctx.save_context(ThreadId(99)).unwrap();
        assert_eq!(saved.program_counter, 0x5000);
    }
}
