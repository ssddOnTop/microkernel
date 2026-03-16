/// Minimal COM1 serial port driver for bare-metal output.
///
/// Programs the 16550 UART at I/O port 0x3F8 for 38400 baud, 8N1.
/// Implements `core::fmt::Write` so it can be used with `write!` macros.

use core::fmt;

const COM1: u16 = 0x3F8;

pub struct SerialPort {
    port: u16,
}

impl SerialPort {
    pub const fn new() -> Self {
        Self { port: COM1 }
    }

    /// Initialize the serial port: 38400 baud, 8 data bits, no parity, 1 stop bit.
    pub unsafe fn init(&self) {
        outb(self.port + 1, 0x00); // Disable all interrupts
        outb(self.port + 3, 0x80); // Enable DLAB (set baud rate divisor)
        outb(self.port + 0, 0x03); // Set divisor to 3 (lo byte) = 38400 baud
        outb(self.port + 1, 0x00); //                  (hi byte)
        outb(self.port + 3, 0x03); // 8 bits, no parity, one stop bit
        outb(self.port + 2, 0xC7); // Enable FIFO, clear them, 14-byte threshold
        outb(self.port + 4, 0x0B); // IRQs enabled, RTS/DSR set
    }

    /// Write a single byte, spin-waiting for the transmit holding register.
    pub fn write_byte(&self, byte: u8) {
        unsafe {
            // Wait for transmit holding register empty (bit 5 of LSR)
            while (inb(self.port + 5) & 0x20) == 0 {
                core::hint::spin_loop();
            }
            outb(self.port, byte);
        }
    }
}

impl fmt::Write for SerialPort {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for byte in s.bytes() {
            if byte == b'\n' {
                self.write_byte(b'\r');
            }
            self.write_byte(byte);
        }
        Ok(())
    }
}

// ── Port I/O helpers ────────────────────────────────────────────

#[inline]
pub unsafe fn outb(port: u16, val: u8) {
    core::arch::asm!("out dx, al", in("dx") port, in("al") val, options(nostack, preserves_flags));
}

#[inline]
pub unsafe fn inb(port: u16) -> u8 {
    let val: u8;
    core::arch::asm!("in al, dx", out("al") val, in("dx") port, options(nostack, preserves_flags));
    val
}

// ── Global serial instance ──────────────────────────────────────

/// Global serial port. Safe for single-core Stage 1-4.
/// Stage 5 wraps this behind a spinlock.
pub static mut SERIAL: SerialPort = SerialPort::new();

/// Print to the serial console (no newline).
#[macro_export]
macro_rules! serial_print {
    ($($arg:tt)*) => {
        $crate::serial::_serial_print(format_args!($($arg)*))
    };
}

/// Print to the serial console with a trailing newline.
#[macro_export]
macro_rules! serial_println {
    () => { $crate::serial_print!("\n") };
    ($($arg:tt)*) => {
        $crate::serial_print!("{}\n", format_args!($($arg)*))
    };
}

#[doc(hidden)]
pub fn _serial_print(args: fmt::Arguments) {
    use fmt::Write;
    unsafe {
        (*(&raw mut SERIAL)).write_fmt(args).unwrap();
    }
}
