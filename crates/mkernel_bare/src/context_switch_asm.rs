/// Assembly-level context switch for x86_64.
///
/// `switch_context` saves callee-saved registers + RFLAGS on the old stack,
/// swaps RSP, and restores from the new stack. Used by the timer ISR
/// when `PreemptionHandler` returns `SwitchTo(new_tid)`.

use core::arch::global_asm;

// The actual context switch is a naked-equivalent function written in
// global_asm! for precise register control.
//
// Calling convention: switch_context(old_rsp: *mut u64, new_rsp: u64)
//   - rdi = pointer to store old RSP
//   - rsi = new RSP value to load
//
// The function:
// 1. Pushes callee-saved registers (RBX, RBP, R12-R15) and RFLAGS
// 2. Stores current RSP to *rdi
// 3. Loads rsi into RSP
// 4. Pops callee-saved registers and RFLAGS
// 5. Returns (to the new thread's saved return address)

global_asm!(
    ".global switch_context",
    ".type switch_context, @function",
    "switch_context:",
    // Save callee-saved registers on old stack
    "    pushfq",           // save RFLAGS
    "    push rbx",
    "    push rbp",
    "    push r12",
    "    push r13",
    "    push r14",
    "    push r15",
    // Save old RSP
    "    mov [rdi], rsp",   // *old_rsp = current RSP
    // Load new RSP
    "    mov rsp, rsi",     // RSP = new_rsp
    // Restore callee-saved registers from new stack
    "    pop r15",
    "    pop r14",
    "    pop r13",
    "    pop r12",
    "    pop rbp",
    "    pop rbx",
    "    popfq",            // restore RFLAGS
    "    ret",              // return to new thread's saved RIP
    ".size switch_context, . - switch_context",
);

extern "C" {
    /// Switch execution context between two threads.
    ///
    /// # Arguments
    /// - `old_rsp`: Pointer where the current RSP will be saved
    /// - `new_rsp`: RSP value to switch to
    ///
    /// # Safety
    /// Must be called with interrupts disabled. Both stack pointers
    /// must be valid kernel stacks.
    pub fn switch_context(old_rsp: *mut u64, new_rsp: u64);
}

/// The initial stack frame layout pushed by `init_context` for a new thread.
/// When `switch_context` pops from this frame, it restores the callee-saved
/// registers and returns to `thread_entry_trampoline`.
#[repr(C)]
pub struct SwitchFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64, // holds the entry point for the trampoline
    pub rbp: u64,
    pub rbx: u64,
    pub rflags: u64,
    pub rip: u64, // return address = thread_entry_trampoline
}

// Thread entry trampoline.
//
// When a newly spawned thread is switched to for the first time,
// `switch_context` returns here. R12 holds the actual entry point
// (set during `init_context`). The trampoline calls it.
//
// If the thread function returns, we halt (threads shouldn't return
// in a kernel, but this prevents undefined behavior).
global_asm!(
    ".global thread_entry_trampoline",
    ".type thread_entry_trampoline, @function",
    "thread_entry_trampoline:",
    "    call r12",            // call the actual thread entry function
    // If the thread returns, halt
    "    cli",
    "1:  hlt",
    "    jmp 1b",
    ".size thread_entry_trampoline, . - thread_entry_trampoline",
);

extern "C" {
    pub fn thread_entry_trampoline();
}
