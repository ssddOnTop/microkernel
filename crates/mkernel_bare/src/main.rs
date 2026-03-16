#![no_std]
#![no_main]

mod boot;
mod serial;
mod gdt;
mod idt;
mod pic;
mod pit;
mod interrupts;
mod kernel;
#[allow(dead_code)]
mod paging;
#[allow(dead_code)]
mod frame_alloc;
#[allow(dead_code)]
mod x86_paging_impl;
#[allow(dead_code)]
mod stack_alloc;
#[allow(dead_code)]
mod context_switch_asm;
#[allow(dead_code)]
mod x86_context_switch_impl;
#[allow(dead_code)]
mod threads;

use core::panic::PanicInfo;

use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::ThreadPriority;
use mkernel_services::infra::Scheduler;

// ── BSS zeroing ─────────────────────────────────────────────────

extern "C" {
    static __bss_start: u8;
    static __bss_end: u8;
}

/// Zero the BSS section before any Rust statics are used.
///
/// # Safety
/// Must be called exactly once at the very start of `kernel_main`.
/// The boot trampoline already zeroed the page-table region in BSS,
/// but we zero the entire range to cover Rust statics.
unsafe fn zero_bss() {
    let start = &__bss_start as *const u8 as *mut u8;
    let end = &__bss_end as *const u8 as *mut u8;
    let len = end as usize - start as usize;
    if len > 0 {
        core::ptr::write_bytes(start, 0, len);
    }
}

// ── Kernel entry point (called from boot.rs trampoline) ─────────

/// Main kernel entry, called by the 32→64 bit trampoline after
/// setting up long mode, identity-mapped paging, and a boot stack.
#[no_mangle]
pub extern "C" fn kernel_main() -> ! {
    unsafe {
        // 0. Zero BSS before touching any statics
        zero_bss();

        // 1. Initialize serial output (COM1)
        (*(&raw mut serial::SERIAL)).init();
    }

    serial_println!("╔══════════════════════════════════════════════╗");
    serial_println!("║       mkernel v0.1.0 bare-metal boot         ║");
    serial_println!("║  target: x86_64  |  cores: 1 (BSP)           ║");
    serial_println!("║  tick_us: 1000   |  time_slice: 10 ticks     ║");
    serial_println!("╚══════════════════════════════════════════════╝");
    serial_println!();

    unsafe {
        // 2. Load GDT
        serial_println!("[boot] Loading GDT...");
        gdt::load_gdt();
        serial_println!("[boot] GDT loaded (null + kernel_code + kernel_data)");

        // 3. Install IDT handlers and load IDT
        serial_println!("[boot] Installing IDT...");
        idt::install_default_handlers();
        interrupts::install_timer_handler();
        idt::load_idt();
        serial_println!("[boot] IDT loaded (vectors 0, 6, 8, 13, 14, 32)");

        // 4. Initialize PIC (remap IRQs to vectors 32-47)
        serial_println!("[boot] Initializing PIC...");
        pic::init_pic();
        serial_println!("[boot] PIC initialized (IRQ0 -> vector 32)");

        // 5. Initialize PIT at 1000 Hz (1ms ticks)
        serial_println!("[boot] Initializing PIT at 1000 Hz...");
        pit::init_pit(1000);
        serial_println!("[boot] PIT armed");

        // 6. Initialize the kernel
        serial_println!("[boot] Initializing kernel subsystems...");
        kernel::init_kernel(1);
        serial_println!("[boot] Kernel initialized (1 core)");

        // 7. Create a domain and spawn threads for the demo
        let k = kernel::kernel();

        let domain_a = k.create_domain(8, 50_000).unwrap();
        serial_println!("[boot] Domain A created (id={}, quota=50000us)", domain_a.0);

        let (t1, _) = k
            .spawn_thread(domain_a, ThreadPriority(5), 0x1000, 0x8000, CoreId(0))
            .unwrap();
        serial_println!("[boot] Thread T{} spawned on core 0", t1.0);

        let (t2, _) = k
            .spawn_thread(domain_a, ThreadPriority(5), 0x2000, 0x9000, CoreId(0))
            .unwrap();
        serial_println!("[boot] Thread T{} spawned on core 0", t2.0);

        // Dequeue T1 as current on core 0
        k.scheduler.dequeue_next(CoreId(0)).unwrap();

        // Set core affinity
        use mkernel_services::infra::ThreadManager;
        k.thread_mgr.set_core_affinity(t1, Some(CoreId(0))).unwrap();
        k.thread_mgr.set_core_affinity(t2, Some(CoreId(0))).unwrap();

        serial_println!("[boot] T{} is current on core 0, T{} in queue", t1.0, t2.0);

        // 8. Signal kernel ready and enable interrupts
        interrupts::set_kernel_ready();
        serial_println!("[boot] Enabling interrupts...");
        serial_println!();
        core::arch::asm!("sti", options(nostack, nomem));
    }

    serial_println!("[boot] Entering idle loop. Timer interrupts will drive scheduling.");
    serial_println!();

    // Idle loop — the timer ISR drives everything
    loop {
        unsafe {
            core::arch::asm!("hlt", options(nostack, nomem));
        }
    }
}

// ── Panic handler ───────────────────────────────────────────────

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    serial_println!("\n!!! KERNEL PANIC !!!");
    if let Some(location) = info.location() {
        serial_println!(
            "  at {}:{}:{}",
            location.file(),
            location.line(),
            location.column()
        );
    }
    serial_println!("  {}", info.message());
    loop {
        unsafe {
            core::arch::asm!("cli; hlt", options(nostack, nomem));
        }
    }
}
