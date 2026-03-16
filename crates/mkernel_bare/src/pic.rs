/// Legacy 8259 PIC (Programmable Interrupt Controller) initialization.
///
/// Remaps IRQ 0-7 to vectors 32-39 and IRQ 8-15 to vectors 40-47
/// to avoid collision with x86 CPU exception vectors (0-31).

use crate::serial::outb;

const PIC1_CMD: u16 = 0x20;
const PIC1_DATA: u16 = 0x21;
const PIC2_CMD: u16 = 0xA0;
const PIC2_DATA: u16 = 0xA1;

const ICW1_INIT: u8 = 0x11; // Initialization + ICW4 needed
const ICW4_8086: u8 = 0x01; // 8086/88 mode

/// Initialize both PICs and remap IRQs.
///
/// After init, IRQ 0 (PIT) maps to interrupt vector 32.
/// All IRQs are masked except IRQ 0 (timer).
///
/// # Safety
/// Must be called once during boot.
pub unsafe fn init_pic() {
    // Save masks (we'll set our own)
    let _mask1 = crate::serial::inb(PIC1_DATA);
    let _mask2 = crate::serial::inb(PIC2_DATA);

    // Start initialization sequence (ICW1)
    outb(PIC1_CMD, ICW1_INIT);
    io_wait();
    outb(PIC2_CMD, ICW1_INIT);
    io_wait();

    // ICW2: Set vector offset
    outb(PIC1_DATA, 32); // IRQ 0-7 -> vectors 32-39
    io_wait();
    outb(PIC2_DATA, 40); // IRQ 8-15 -> vectors 40-47
    io_wait();

    // ICW3: Tell master PIC there is a slave at IRQ2
    outb(PIC1_DATA, 0x04); // bit 2 = IRQ2 has slave
    io_wait();
    outb(PIC2_DATA, 0x02); // slave cascade identity = 2
    io_wait();

    // ICW4: 8086 mode
    outb(PIC1_DATA, ICW4_8086);
    io_wait();
    outb(PIC2_DATA, ICW4_8086);
    io_wait();

    // Mask all IRQs except IRQ 0 (PIT timer) on PIC1
    outb(PIC1_DATA, 0xFE); // 1111_1110 = only IRQ0 unmasked
    io_wait();
    outb(PIC2_DATA, 0xFF); // all masked on PIC2
}

/// Send End-of-Interrupt to the PIC(s).
pub unsafe fn send_eoi(irq: u8) {
    if irq >= 8 {
        outb(PIC2_CMD, 0x20);
    }
    outb(PIC1_CMD, 0x20);
}

/// Small I/O wait by writing to an unused port.
#[inline]
unsafe fn io_wait() {
    outb(0x80, 0);
}
