/// Programmable Interval Timer (8253/8254) driver.
///
/// Programs channel 0 in rate-generator mode (mode 2) to fire IRQ 0
/// at a configurable frequency.

use crate::serial::outb;

const PIT_CHANNEL0: u16 = 0x40;
const PIT_COMMAND: u16 = 0x43;

/// The PIT oscillator frequency in Hz.
const PIT_FREQUENCY: u32 = 1_193_182;

/// Initialize the PIT to fire at the given frequency (in Hz).
///
/// For a 1 ms tick (matching TICK_US=1000 in the kernel), use `init_pit(1000)`.
///
/// # Safety
/// Must be called once during boot after PIC is initialized.
pub unsafe fn init_pit(frequency_hz: u32) {
    let divisor = if frequency_hz == 0 {
        0xFFFF
    } else {
        let d = PIT_FREQUENCY / frequency_hz;
        if d > 0xFFFF { 0xFFFF } else if d < 1 { 1 } else { d }
    };

    // Command byte: channel 0, lobyte/hibyte access, mode 2 (rate generator), binary
    outb(PIT_COMMAND, 0x34);
    outb(PIT_CHANNEL0, (divisor & 0xFF) as u8);       // low byte
    outb(PIT_CHANNEL0, ((divisor >> 8) & 0xFF) as u8); // high byte
}
