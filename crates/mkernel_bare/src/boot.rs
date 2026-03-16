// 32-bit → 64-bit boot trampoline for Multiboot1.
//
// QEMU `-kernel` loads a Multiboot1 ELF and drops into 32-bit protected mode
// with paging disabled. This module provides:
//
// 1. The Multiboot1 header (magic + flags + checksum)
// 2. A 32-bit entry `_start` that:
//    a. Sets up a boot stack
//    b. Identity-maps the first 1 GiB with 2 MiB pages (PAE)
//    c. Enables PAE in CR4, sets EFER.LME, loads CR3, enables paging
//    d. Loads a minimal 64-bit GDT
//    e. Far jumps to `_start64` in 64-bit long mode
// 3. `_start64` calls into Rust `kernel_main`

// We emit this as pure `global_asm!` so the assembler can produce both
// 32-bit and 64-bit instructions in the same compilation unit.

core::arch::global_asm!(
    // ── Multiboot1 header (must be in first 8 KiB of binary) ───────
    ".section .multiboot_header, \"a\"",
    ".align 4",
    "multiboot_header:",
    ".long 0x1BADB002",          // magic
    ".long 0x00000003",          // flags: page-align + memory map
    ".long -(0x1BADB002 + 0x00000003)", // checksum

    // ── 32-bit bootstrap code ──────────────────────────────────────
    ".section .text",
    ".code32",
    ".global _start",
    "_start:",

    // Write 'B' to COM1 (0x3F8) to prove we're executing 32-bit code
    "mov dx, 0x3F8",
    "mov al, 0x42",   // 'B'
    "out dx, al",

    // Set up a boot stack (16 KiB, defined at end of this file)
    "lea esp, [boot_stack_top]",

    // ── Build identity-map page tables for first 1 GiB ─────────
    //
    // PML4[0]  → PDPT
    // PDPT[0]  → PD
    // PD[0..511] → 2 MiB huge pages covering 0..1 GiB
    //
    // All tables are page-aligned (4 KiB) and zeroed in BSS.

    // Zero the page table area (3 pages = 12288 bytes)
    "lea edi, [boot_pml4]",
    "xor eax, eax",
    "mov ecx, 3072",     // 12288 / 4 = 3072 dwords
    "rep stosd",

    // PML4[0] = &PDPT | PRESENT | WRITABLE
    "lea eax, [boot_pdpt]",
    "or  eax, 0x03",
    "mov [boot_pml4], eax",

    // PDPT[0] = &PD | PRESENT | WRITABLE
    "lea eax, [boot_pd]",
    "or  eax, 0x03",
    "mov [boot_pdpt], eax",

    // Fill PD[0..511] with 2 MiB huge pages: addr | PRESENT | WRITABLE | HUGE
    "lea edi, [boot_pd]",
    "mov eax, 0x83",     // 0x0 | PS(bit7) | RW(bit1) | P(bit0)
    "mov ecx, 512",
    "1:",
    "mov [edi], eax",
    "add eax, 0x200000", // next 2 MiB
    "add edi, 8",
    "loop 1b",

    // ── Enable PAE (CR4.PAE = bit 5) ──────────────────────────
    "mov eax, cr4",
    "or  eax, (1 << 5)",
    "mov cr4, eax",

    // ── Load CR3 with PML4 physical address ───────────────────
    "lea eax, [boot_pml4]",
    "mov cr3, eax",

    // ── Enable long mode in EFER MSR (bit 8 = LME) ───────────
    "mov ecx, 0xC0000080",  // IA32_EFER MSR
    "rdmsr",
    "or  eax, (1 << 8)",
    "wrmsr",

    // ── Enable paging (CR0.PG = bit 31, also ensure PE = bit 0) ─
    "mov eax, cr0",
    "or  eax, (1 << 31)",
    "mov cr0, eax",

    // ── Load 64-bit GDT and far jump to long mode ────────────
    "lgdt [boot_gdt_desc]",
    "ljmp 0x08, offset _start64",

    // ── 64-bit entry ───────────────────────────────────────────
    ".code64",
    "_start64:",

    // Reload data segments with 64-bit kernel data selector
    "mov ax, 0x10",
    "mov ds, ax",
    "mov es, ax",
    "mov fs, ax",
    "mov gs, ax",
    "mov ss, ax",

    // Extend stack pointer to 64-bit
    "mov rsp, offset boot_stack_top",

    // Call Rust entry point (never returns)
    "call kernel_main",

    // Fallback halt
    "2:",
    "cli",
    "hlt",
    "jmp 2b",

    // ── Boot GDT (minimal, just enough for the 32→64 transition) ──
    ".align 16",
    "boot_gdt:",
    ".quad 0",                          // null descriptor
    ".quad 0x00AF9A000000FFFF",         // code: P=1 DPL=0 S=1 Type=0xA L=1 D=0 G=1
    ".quad 0x00CF92000000FFFF",         // data: P=1 DPL=0 S=1 Type=0x2 D/B=1 G=1

    "boot_gdt_desc:",
    ".word boot_gdt_desc - boot_gdt - 1",  // limit
    ".long boot_gdt",                       // base (32-bit address is fine, we're < 4 GiB)

    // ── Page tables (in their own section, NOT in .bss) ──────────
    // These must survive the Rust zero_bss call since paging is
    // already active when kernel_main runs.
    ".section .boot_page_tables, \"aw\", @nobits",
    ".align 4096",
    "boot_pml4: .space 4096",
    "boot_pdpt: .space 4096",
    "boot_pd:   .space 4096",

    // ── Boot stack (also in its own section to survive zero_bss) ─
    ".section .boot_stack, \"aw\", @nobits",
    ".align 16",
    "boot_stack_bottom: .space 131072",   // 128 KiB — enough for large struct init
    "boot_stack_top:",
);
