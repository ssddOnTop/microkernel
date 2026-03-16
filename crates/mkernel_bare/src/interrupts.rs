/// Interrupt handler stubs and Rust-level handlers.
///
/// Vector 32 (timer IRQ0) handler that drives the kernel tick loop.

use core::sync::atomic::{AtomicU64, Ordering};

/// Global tick counter incremented by the timer ISR.
pub static TICK_COUNT: AtomicU64 = AtomicU64::new(0);

/// Whether the kernel has been initialized and tick dispatch is safe.
static KERNEL_READY: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Signal that the kernel is ready for tick dispatch.
pub fn set_kernel_ready() {
    KERNEL_READY.store(true, Ordering::Release);
}

// ── Timer ISR assembly stub ─────────────────────────────────────

core::arch::global_asm!(
    // Vector 32: Timer interrupt (IRQ0 via PIC)
    // Save all GPRs, call the Rust handler, restore, iretq.
    ".global _isr_timer",
    "_isr_timer:",
    "push rax",
    "push rcx",
    "push rdx",
    "push rbx",
    "push rbp",
    "push rsi",
    "push rdi",
    "push r8",
    "push r9",
    "push r10",
    "push r11",
    "push r12",
    "push r13",
    "push r14",
    "push r15",

    // First arg (RDI) = pointer to saved regs on stack
    "mov rdi, rsp",
    "call _timer_handler_rust",

    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop r11",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rdi",
    "pop rsi",
    "pop rbp",
    "pop rbx",
    "pop rdx",
    "pop rcx",
    "pop rax",
    "iretq",
);

extern "C" {
    pub fn _isr_timer();
}

/// Rust-level timer interrupt handler.
///
/// Called from the assembly stub with all GPRs saved on the stack.
/// Increments the tick counter, attempts kernel tick dispatch, sends EOI.
#[no_mangle]
extern "C" fn _timer_handler_rust(_saved_regs: *const u64) {
    let tick = TICK_COUNT.fetch_add(1, Ordering::Relaxed) + 1;

    if KERNEL_READY.load(Ordering::Acquire) {
        // Dispatch to the kernel tick handler.
        // Safety: kernel is initialized, we're in interrupt context on the BSP.
        unsafe {
            crate::kernel::handle_timer_tick(tick);
        }
    }

    // Send EOI to PIC (IRQ 0)
    unsafe {
        crate::pic::send_eoi(0);
    }
}

/// Install the timer interrupt handler at vector 32.
///
/// # Safety
/// Must be called before enabling interrupts.
pub unsafe fn install_timer_handler() {
    crate::idt::set_handler(32, _isr_timer as *const () as u64);
}
