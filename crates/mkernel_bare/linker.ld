ENTRY(_start)

SECTIONS {
    . = 1M;

    .multiboot_header : ALIGN(4) {
        KEEP(*(.multiboot_header))
    }

    .text : ALIGN(4K) {
        *(.text .text.*)
    }

    .rodata : ALIGN(4K) {
        *(.rodata .rodata.*)
    }

    .data : ALIGN(4K) {
        *(.data .data.*)
    }

    .bss : ALIGN(4K) {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        __bss_end = .;
    }

    /* Boot page tables: MUST be after .bss so zero_bss doesn't destroy them */
    .boot_page_tables : ALIGN(4K) {
        *(.boot_page_tables)
    }

    /* Boot stack: also outside .bss */
    .boot_stack : ALIGN(16) {
        *(.boot_stack)
    }

    /DISCARD/ : {
        *(.eh_frame)
        *(.comment)
        *(.note*)
    }
}
