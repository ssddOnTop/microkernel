/// A physical memory address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PhysicalAddress(pub usize);

/// A virtual memory address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VirtualAddress(pub usize);

/// Supported page sizes for memory mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSize {
    /// 4 KiB — standard page.
    FourKiB,
    /// 2 MiB — large page.
    TwoMiB,
    /// 1 GiB — huge page.
    OneGiB,
}

/// Permission flags for a memory region or page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryPermissions {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

/// Describes a contiguous region of virtual memory with associated
/// physical backing and permission attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryRegion {
    /// Starting virtual address of the region.
    pub virt_start: VirtualAddress,
    /// Starting physical address backing this region.
    pub phys_start: PhysicalAddress,
    /// Size of the region in bytes.
    pub size: usize,
    /// Access permissions for this region.
    pub permissions: MemoryPermissions,
    /// Page granularity used for this region.
    pub page_size: PageSize,
}
