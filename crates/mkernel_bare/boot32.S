# 32-bit Multiboot1 bootstrap for mkernel_bare.
#
# Assembled as i386 ELF object, linked with the 64-bit kernel.
# Provides: Multiboot header, 32→64 mode transition, calls kernel_main.
#
# Build: as --32 -o boot32.o boot32.S
# Link:  ld -m elf_x86_64 -T linker.ld boot32.o <kernel objects> -o kernel.elf

.set MULTIBOOT_MAGIC,    0x1BADB002
.set MULTIBOOT_FLAGS,    0x00000003   # page-align + meminfo
.set MULTIBOOT_CHECKSUM, -(MULTIBOOT_MAGIC + MULTIBOOT_FLAGS)

# ── Multiboot header (must be in first 8 KiB) ──────────────────
.section .multiboot_header, "a"
.align 4
multiboot_header:
    .long MULTIBOOT_MAGIC
    .long MULTIBOOT_FLAGS
    .long MULTIBOOT_CHECKSUM

# ── 32-bit entry point ──────────────────────────────────────────
.section .text
.code32
.global _start
_start:
    # Disable interrupts
    cli

    # Set up boot stack
    lea esp, boot_stack_top

    # ── Zero the page table area (3 * 4096 = 12288 bytes) ────
    lea edi, boot_pml4
    xor eax, eax
    mov ecx, 3072          # 12288 / 4
    rep stosd

    # ── Build identity-map page tables ────────────────────────
    # PML4[0] → PDPT
    lea eax, boot_pdpt
    or  eax, 0x03          # present + writable
    mov [boot_pml4], eax

    # PDPT[0] → PD
    lea eax, boot_pd
    or  eax, 0x03
    mov [boot_pdpt], eax

    # PD[0..511] → 2 MiB huge pages (identity map first 1 GiB)
    lea edi, boot_pd
    mov eax, 0x83          # present + writable + huge (2 MiB)
    mov ecx, 512
.fill_pd:
    mov [edi], eax
    add eax, 0x200000
    add edi, 8
    loop .fill_pd

    # ── Enable PAE (CR4 bit 5) ────────────────────────────────
    mov eax, cr4
    or  eax, (1 << 5)
    mov cr4, eax

    # ── Load PML4 into CR3 ────────────────────────────────────
    lea eax, boot_pml4
    mov cr3, eax

    # ── Enable long mode (EFER.LME = bit 8) ──────────────────
    mov ecx, 0xC0000080
    rdmsr
    or  eax, (1 << 8)
    wrmsr

    # ── Enable paging (CR0.PG = bit 31) ──────────────────────
    mov eax, cr0
    or  eax, (1 << 31)
    mov cr0, eax

    # ── Load 64-bit GDT and far jump to long mode ────────────
    lgdt boot_gdt_desc
    ljmp $0x08, $_start64

# ── 64-bit entry ────────────────────────────────────────────────
.code64
_start64:
    # Reload segment registers
    mov ax, 0x10
    mov ds, ax
    mov es, ax
    mov fs, ax
    mov gs, ax
    mov ss, ax

    # Set up 64-bit stack
    movabs rsp, offset boot_stack_top

    # Call Rust kernel_main (never returns)
    call kernel_main

    # Fallback halt
.hang:
    cli
    hlt
    jmp .hang

# ── Boot GDT ───────────────────────────────────────────────────
.align 16
boot_gdt:
    .quad 0                          # null
    .quad 0x00AF9A000000FFFF         # 64-bit code: P DPL=0 S Type=0xA L=1 D=0
    .quad 0x00CF92000000FFFF         # data: P DPL=0 S Type=0x2 D/B=1 G=1
boot_gdt_end:

boot_gdt_desc:
    .word boot_gdt_end - boot_gdt - 1
    .long boot_gdt

# ── Page tables (BSS, page-aligned) ────────────────────────────
.section .bss
.align 4096
boot_pml4: .space 4096
boot_pdpt: .space 4096
boot_pd:   .space 4096

# ── Boot stack (16 KiB) ────────────────────────────────────────
.align 16
boot_stack_bottom: .space 16384
boot_stack_top:
