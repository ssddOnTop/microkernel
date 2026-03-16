/// x86_64 context switch implementation of the `ContextSwitch` trait.
///
/// Uses real register save/restore via the `switch_context` assembly
/// routine and manages per-thread kernel stacks.

use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::ContextFrame;
use mkernel_domain::thread::ThreadId;
use mkernel_services::hal::ContextSwitch;

use crate::context_switch_asm::{thread_entry_trampoline, SwitchFrame};
use crate::stack_alloc;

/// Maximum number of threads we can track.
const MAX_THREADS: usize = 256;

/// Per-thread kernel state: saved RSP and allocated stack top.
#[derive(Clone, Copy)]
struct ThreadKernelState {
    /// Saved kernel RSP (where switch_context will resume).
    saved_rsp: u64,
    /// Top of the allocated kernel stack (for deallocation).
    stack_top: *mut u8,
    /// Whether this slot is in use.
    active: bool,
}

impl ThreadKernelState {
    const fn empty() -> Self {
        Self {
            saved_rsp: 0,
            stack_top: core::ptr::null_mut(),
            active: false,
        }
    }
}

/// The x86_64 real context switch implementation.
pub struct X86ContextSwitchImpl {
    threads: [ThreadKernelState; MAX_THREADS],
}

#[allow(dead_code)]
impl X86ContextSwitchImpl {
    pub const fn new() -> Self {
        Self {
            threads: [const { ThreadKernelState::empty() }; MAX_THREADS],
        }
    }

    fn slot(&self, tid: ThreadId) -> Result<usize, KernelError> {
        let idx = tid.0 as usize % MAX_THREADS;
        Ok(idx)
    }

    /// Get the saved RSP for a thread. Used by the timer ISR.
    pub fn get_saved_rsp(&self, tid: ThreadId) -> Option<u64> {
        let idx = tid.0 as usize % MAX_THREADS;
        if self.threads[idx].active {
            Some(self.threads[idx].saved_rsp)
        } else {
            None
        }
    }

    /// Set the saved RSP for a thread (after switch_context stores it).
    pub fn set_saved_rsp(&mut self, tid: ThreadId, rsp: u64) {
        let idx = tid.0 as usize % MAX_THREADS;
        if self.threads[idx].active {
            self.threads[idx].saved_rsp = rsp;
        }
    }

    /// Deallocate the kernel stack for a thread.
    pub fn free_stack(&mut self, tid: ThreadId) {
        let idx = tid.0 as usize % MAX_THREADS;
        if self.threads[idx].active {
            let stack_top = self.threads[idx].stack_top;
            if !stack_top.is_null() {
                unsafe { stack_alloc::deallocate_stack(stack_top) };
            }
            self.threads[idx] = ThreadKernelState::empty();
        }
    }
}

impl ContextSwitch for X86ContextSwitchImpl {
    fn init_context(
        &mut self,
        thread_id: ThreadId,
        entry_point: usize,
        stack_pointer: usize,
    ) -> Result<ContextFrame, KernelError> {
        let idx = self.slot(thread_id)?;

        // Allocate a kernel stack for this thread
        let stack_top = unsafe {
            stack_alloc::allocate_stack().ok_or(KernelError::ResourceExhausted)?
        };

        // Set up the initial switch frame on the kernel stack.
        // When switch_context pops from this frame, it will:
        // 1. Pop R15-R12, RBP, RBX (all 0 except R12 = entry_point)
        // 2. Pop RFLAGS (interrupts enabled: 0x202)
        // 3. ret → thread_entry_trampoline (which calls R12)
        let frame_ptr = unsafe {
            let sp = stack_top as u64;
            let frame_addr = sp - core::mem::size_of::<SwitchFrame>() as u64;
            let frame = &mut *(frame_addr as *mut SwitchFrame);
            frame.r15 = 0;
            frame.r14 = 0;
            frame.r13 = 0;
            frame.r12 = entry_point as u64; // entry point for the trampoline
            frame.rbp = 0;
            frame.rbx = 0;
            frame.rflags = 0x202; // IF=1 (interrupts enabled after iretq is not needed; popfq handles it)
            frame.rip = thread_entry_trampoline as *const () as u64;
            frame_addr
        };

        self.threads[idx] = ThreadKernelState {
            saved_rsp: frame_ptr,
            stack_top,
            active: true,
        };

        // Return a ContextFrame matching the domain type
        let ctx = ContextFrame {
            program_counter: entry_point,
            stack_pointer,
            flags: 0x202,
            general_registers: [0usize; mkernel_domain::hal_types::NUM_GENERAL_REGISTERS],
        };
        Ok(ctx)
    }

    fn save_context(&mut self, thread_id: ThreadId) -> Result<ContextFrame, KernelError> {
        let idx = self.slot(thread_id)?;
        if !self.threads[idx].active {
            return Err(KernelError::InvalidThread);
        }

        // The actual save happens in switch_context assembly.
        // Here we just return the stored state as a ContextFrame.
        let ctx = ContextFrame {
            program_counter: 0,
            stack_pointer: self.threads[idx].saved_rsp as usize,
            flags: 0,
            general_registers: [0usize; mkernel_domain::hal_types::NUM_GENERAL_REGISTERS],
        };
        Ok(ctx)
    }

    fn restore_context(
        &mut self,
        thread_id: ThreadId,
        context: &ContextFrame,
    ) -> Result<(), KernelError> {
        let idx = self.slot(thread_id)?;
        if !self.threads[idx].active {
            return Err(KernelError::InvalidThread);
        }

        // Update stored RSP from the context frame
        self.threads[idx].saved_rsp = context.stack_pointer as u64;
        Ok(())
    }
}
