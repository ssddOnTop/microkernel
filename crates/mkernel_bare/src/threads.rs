/// Test thread functions for Stage 4 verification.
///
/// These are simple loop functions that print characters to serial,
/// proving that real preemptive context switching is working.

/// Thread A: prints "A" to serial in a busy loop.
pub extern "C" fn thread_a_fn() {
    let mut count: u64 = 0;
    loop {
        count = count.wrapping_add(1);
        // Print every ~1M iterations to avoid flooding serial
        if count % 1_000_000 == 0 {
            crate::serial_print!("A");
        }
        // Busy wait — the timer will preempt us
        core::hint::spin_loop();
    }
}

/// Thread B: prints "B" to serial in a busy loop.
pub extern "C" fn thread_b_fn() {
    let mut count: u64 = 0;
    loop {
        count = count.wrapping_add(1);
        if count % 1_000_000 == 0 {
            crate::serial_print!("B");
        }
        core::hint::spin_loop();
    }
}

/// Thread C: prints "C" to serial in a busy loop.
#[allow(dead_code)]
pub extern "C" fn thread_c_fn() {
    let mut count: u64 = 0;
    loop {
        count = count.wrapping_add(1);
        if count % 1_000_000 == 0 {
            crate::serial_print!("C");
        }
        core::hint::spin_loop();
    }
}
