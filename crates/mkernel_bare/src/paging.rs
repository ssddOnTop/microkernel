/// x86_64 4-level page table structures and manipulation.
///
/// Supports 4KiB, 2MiB, and 1GiB page sizes via the standard
/// PML4 -> PDPT -> PD -> PT hierarchy.

/// Page table entry flag bits.
pub const PRESENT: u64 = 1 << 0;
pub const WRITABLE: u64 = 1 << 1;
pub const USER: u64 = 1 << 2;
pub const WRITE_THROUGH: u64 = 1 << 3;
pub const CACHE_DISABLE: u64 = 1 << 4;
pub const HUGE_PAGE: u64 = 1 << 7;
pub const NO_EXECUTE: u64 = 1 << 63;

/// Mask to extract the physical address from a page table entry.
pub const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;

/// A 512-entry page table, 4KiB aligned.
#[repr(C, align(4096))]
pub struct PageTable {
    pub entries: [u64; 512],
}

impl PageTable {
    pub const fn new() -> Self {
        Self { entries: [0; 512] }
    }

    #[inline]
    pub fn entry(&self, index: usize) -> u64 {
        self.entries[index]
    }

    #[inline]
    pub fn set_entry(&mut self, index: usize, value: u64) {
        self.entries[index] = value;
    }

    /// Check if a given entry is present.
    #[inline]
    pub fn is_present(&self, index: usize) -> bool {
        self.entries[index] & PRESENT != 0
    }

    /// Get the physical address from an entry.
    #[inline]
    pub fn phys_addr(&self, index: usize) -> u64 {
        self.entries[index] & ADDR_MASK
    }
}

/// Map `MemoryPermissions` to x86_64 page table flags.
pub fn permissions_to_flags(perms: mkernel_domain::memory::MemoryPermissions) -> u64 {
    let mut flags = PRESENT; // all mapped pages are present and readable
    if perms.write {
        flags |= WRITABLE;
    }
    if !perms.execute {
        flags |= NO_EXECUTE;
    }
    flags
}

/// Invalidate a single TLB entry for the given virtual address.
#[inline]
pub unsafe fn invlpg(addr: usize) {
    core::arch::asm!("invlpg [{}]", in(reg) addr, options(nostack, preserves_flags));
}

/// Flush the entire TLB by reloading CR3.
#[inline]
pub unsafe fn flush_tlb_all() {
    let cr3: u64;
    core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nostack, preserves_flags));
    core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nostack, preserves_flags));
}

/// Page table indices for a given virtual address.
pub struct VirtAddrIndices {
    pub pml4: usize,
    pub pdpt: usize,
    pub pd: usize,
    pub pt: usize,
}

impl VirtAddrIndices {
    pub fn from_addr(virt: usize) -> Self {
        Self {
            pml4: (virt >> 39) & 0x1FF,
            pdpt: (virt >> 30) & 0x1FF,
            pd: (virt >> 21) & 0x1FF,
            pt: (virt >> 12) & 0x1FF,
        }
    }
}
