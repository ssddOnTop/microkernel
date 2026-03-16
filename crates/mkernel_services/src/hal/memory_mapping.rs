use mkernel_domain::error::KernelError;
use mkernel_domain::memory::{MemoryPermissions, PageSize, PhysicalAddress, VirtualAddress};

/// Hardware abstraction for page table and TLB operations.
///
/// Performs the actual platform-specific page table manipulation.
/// The logical memory management (allocation tracking, permission
/// policy) is handled by `MemoryManager` in the infra layer; this
/// trait deals only with the hardware mapping mechanics.
pub trait MemoryMapping {
    /// Map a single page from a virtual address to a physical address.
    fn map_page(
        &mut self,
        virt_addr: VirtualAddress,
        phys_addr: PhysicalAddress,
        page_size: PageSize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError>;

    /// Unmap a single page at the given virtual address.
    fn unmap_page(
        &mut self,
        virt_addr: VirtualAddress,
        page_size: PageSize,
    ) -> Result<(), KernelError>;

    /// Flush TLB entries for the given virtual address range.
    fn flush_tlb(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
    ) -> Result<(), KernelError>;

    /// Update permissions on an already-mapped page.
    fn set_page_permissions(
        &mut self,
        virt_addr: VirtualAddress,
        page_size: PageSize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError>;
}
