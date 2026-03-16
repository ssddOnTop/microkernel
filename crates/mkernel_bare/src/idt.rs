/// 256-entry Interrupt Descriptor Table for x86_64.
///
/// Each entry is a 16-byte gate descriptor. We install handlers for critical
/// CPU exception vectors (0, 6, 8, 13, 14) and vector 32 (timer IRQ).

use core::arch::asm;
use core::mem::size_of;

/// A single IDT gate descriptor (16 bytes).
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct IdtEntry {
    offset_low: u16,  // bits 0..15 of handler address
    selector: u16,    // GDT code segment selector (0x08)
    ist: u8,          // IST index (0 = no IST)
    type_attr: u8,    // gate type + DPL + present
    offset_mid: u16,  // bits 16..31
    offset_high: u32, // bits 32..63
    reserved: u32,
}

impl IdtEntry {
    const fn missing() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_mid: 0,
            offset_high: 0,
            reserved: 0,
        }
    }

    /// Set the handler for this entry.
    ///
    /// `handler`: address of the handler function.
    /// `selector`: GDT code segment selector (0x08 for kernel code).
    /// `ist`: IST index (0 = no IST, 1-7 for IST stacks).
    fn set_handler(&mut self, handler: u64, selector: u16, ist: u8) {
        self.offset_low = handler as u16;
        self.offset_mid = (handler >> 16) as u16;
        self.offset_high = (handler >> 32) as u32;
        self.selector = selector;
        self.ist = ist;
        // 0x8E = Present | DPL=0 | 64-bit Interrupt Gate
        self.type_attr = 0x8E;
        self.reserved = 0;
    }
}

/// The full 256-entry IDT.
#[repr(C, align(16))]
pub struct Idt {
    entries: [IdtEntry; 256],
}

/// IDT pointer structure for `lidt`.
#[repr(C, packed)]
struct IdtDescriptor {
    size: u16,
    offset: u64,
}

/// Static IDT instance.
static mut IDT: Idt = Idt {
    entries: [IdtEntry::missing(); 256],
};

/// Install a handler for a given interrupt vector.
///
/// # Safety
/// Must be called before `load_idt()`.
pub unsafe fn set_handler(vector: u8, handler: u64) {
    (*(&raw mut IDT)).entries[vector as usize].set_handler(handler, 0x08, 0);
}

/// Load the IDT register.
///
/// # Safety
/// Must be called after all handlers are installed.
pub unsafe fn load_idt() {
    let desc = IdtDescriptor {
        size: (size_of::<Idt>() - 1) as u16,
        offset: &raw const IDT as *const _ as u64,
    };
    asm!(
        "lidt [{}]",
        in(reg) &desc,
        options(nostack, preserves_flags),
    );
}

// ── Exception handler stubs ─────────────────────────────────────
//
// We use `global_asm!` for the stubs because they need precise control
// over the stack layout. Each stub pushes a dummy error code (if the
// CPU doesn't push one), then the vector number, then jumps to a
// common handler.

core::arch::global_asm!(
    // Common fault handler — called with vector number and error code on stack.
    // Stack layout on entry:
    //   [rsp+0]  = vector number (pushed by stub)
    //   [rsp+8]  = error code (real or dummy 0)
    //   [rsp+16] = RIP   (pushed by CPU)
    //   [rsp+24] = CS
    //   [rsp+32] = RFLAGS
    //   [rsp+40] = RSP
    //   [rsp+48] = SS
    ".global _common_fault_handler",
    "_common_fault_handler:",
    "push rax",
    "push rdi",
    "push rsi",
    // RDI = vector number, RSI = error code
    "mov rdi, [rsp + 24]",  // vector (at rsp+24 after 3 pushes)
    "mov rsi, [rsp + 32]",  // error code
    "call _fault_handler_rust",
    "pop rsi",
    "pop rdi",
    "pop rax",
    "add rsp, 16",          // pop vector + error code
    "iretq",

    // Vector 0: Divide Error (no error code)
    ".global _isr_divide_error",
    "_isr_divide_error:",
    "push 0",               // dummy error code
    "push 0",               // vector number
    "jmp _common_fault_handler",

    // Vector 6: Invalid Opcode (no error code)
    ".global _isr_invalid_opcode",
    "_isr_invalid_opcode:",
    "push 0",
    "push 6",
    "jmp _common_fault_handler",

    // Vector 8: Double Fault (has error code, always 0)
    ".global _isr_double_fault",
    "_isr_double_fault:",
    // CPU pushes error code
    "push 8",               // vector number
    "jmp _common_fault_handler",

    // Vector 13: General Protection Fault (has error code)
    ".global _isr_gpf",
    "_isr_gpf:",
    "push 13",
    "jmp _common_fault_handler",

    // Vector 14: Page Fault (has error code)
    ".global _isr_page_fault",
    "_isr_page_fault:",
    "push 14",
    "jmp _common_fault_handler",
);

extern "C" {
    fn _isr_divide_error();
    fn _isr_invalid_opcode();
    fn _isr_double_fault();
    fn _isr_gpf();
    fn _isr_page_fault();
}

/// Rust-level fault handler called from assembly stubs.
#[no_mangle]
extern "C" fn _fault_handler_rust(vector: u64, error_code: u64) {
    crate::serial_println!(
        "\n!!! CPU EXCEPTION: vector={}, error_code={:#x}",
        vector,
        error_code
    );
    crate::serial_println!("System halted.");
    loop {
        unsafe { core::arch::asm!("cli; hlt", options(nostack, nomem, noreturn)); }
    }
}

/// Install all default exception handlers.
///
/// # Safety
/// Must be called before `load_idt()`.
pub unsafe fn install_default_handlers() {
    set_handler(0, _isr_divide_error as *const () as u64);
    set_handler(6, _isr_invalid_opcode as *const () as u64);
    set_handler(8, _isr_double_fault as *const () as u64);
    set_handler(13, _isr_gpf as *const () as u64);
    set_handler(14, _isr_page_fault as *const () as u64);
}
