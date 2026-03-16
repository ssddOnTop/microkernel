/// Minimal 64-bit Global Descriptor Table for x86_64.
///
/// Contains: null descriptor, kernel code (0x08), kernel data (0x10).
/// Long mode requires L=1 in the code segment for 64-bit execution.

use core::arch::asm;
use core::mem::size_of;

/// A single GDT entry (8 bytes).
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct GdtEntry {
    limit_low: u16,
    base_low: u16,
    base_mid: u8,
    access: u8,
    granularity: u8,
    base_high: u8,
}

impl GdtEntry {
    const fn null() -> Self {
        Self {
            limit_low: 0,
            base_low: 0,
            base_mid: 0,
            access: 0,
            granularity: 0,
            base_high: 0,
        }
    }

    /// Kernel code segment: Present, DPL=0, Execute/Read, L=1 (long mode).
    const fn kernel_code() -> Self {
        Self {
            limit_low: 0xFFFF,
            base_low: 0,
            base_mid: 0,
            access: 0x9A, // P=1, DPL=00, S=1, Type=Execute/Read
            granularity: 0xA0, // L=1 (long mode), D=0, G=0
            base_high: 0,
        }
    }

    /// Kernel data segment: Present, DPL=0, Read/Write.
    const fn kernel_data() -> Self {
        Self {
            limit_low: 0xFFFF,
            base_low: 0,
            base_mid: 0,
            access: 0x92, // P=1, DPL=00, S=1, Type=Read/Write
            granularity: 0xC0, // D/B=1, G=1
            base_high: 0,
        }
    }
}

/// The GDT with 3 entries: null, kernel code, kernel data.
#[repr(C, align(16))]
pub struct Gdt {
    null: GdtEntry,
    kernel_code: GdtEntry,
    kernel_data: GdtEntry,
}

/// GDT pointer structure for `lgdt`.
#[repr(C, packed)]
struct GdtDescriptor {
    size: u16,
    offset: u64,
}

/// Static GDT instance.
static GDT: Gdt = Gdt {
    null: GdtEntry::null(),
    kernel_code: GdtEntry::kernel_code(),
    kernel_data: GdtEntry::kernel_data(),
};

/// Load the GDT and reload all segment registers.
///
/// # Safety
/// Must be called exactly once during boot on the BSP.
pub unsafe fn load_gdt() {
    let desc = GdtDescriptor {
        size: (size_of::<Gdt>() - 1) as u16,
        offset: &GDT as *const _ as u64,
    };

    asm!(
        // Load GDT register
        "lgdt [{desc}]",

        // Reload CS via a far return: push selector 0x08, push return addr, retfq
        "push 0x08",
        "lea {tmp}, [rip + 2f]",
        "push {tmp}",
        "retfq",
        "2:",

        // Reload data segment registers with selector 0x10
        "mov ax, 0x10",
        "mov ds, ax",
        "mov es, ax",
        "mov fs, ax",
        "mov gs, ax",
        "mov ss, ax",

        desc = in(reg) &desc,
        tmp = lateout(reg) _,
        out("rax") _,
        options(preserves_flags),
    );
}
