use mkernel_domain::error::KernelError;
use mkernel_domain::memory::{MemoryPermissions, MemoryRegion, PhysicalAddress, VirtualAddress};
use mkernel_domain::resource::DomainId;

/// Manages virtual-to-physical memory mappings and region allocation
/// at the kernel level.
///
/// This trait handles logical memory management (allocation, permission
/// tracking). The actual page table manipulation is delegated to the
/// `MemoryMapping` HAL trait; the services layer coordinates between
/// the two.
pub trait MemoryManager {
    /// Allocate a new memory region within a resource domain.
    ///
    /// Returns a `MemoryRegion` descriptor with the assigned virtual and
    /// physical addresses.
    fn allocate_region(
        &mut self,
        domain_id: DomainId,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<MemoryRegion, KernelError>;

    /// Deallocate a previously allocated memory region.
    fn deallocate_region(
        &mut self,
        virt_addr: VirtualAddress,
    ) -> Result<(), KernelError>;

    /// Create a mapping from a virtual address to a physical address
    /// within a domain's address space.
    fn map_region(
        &mut self,
        domain_id: DomainId,
        virt_addr: VirtualAddress,
        phys_addr: PhysicalAddress,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError>;

    /// Remove a virtual-to-physical mapping.
    fn unmap_region(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
    ) -> Result<(), KernelError>;

    /// Update the permissions on an existing memory region.
    fn set_permissions(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError>;
}
