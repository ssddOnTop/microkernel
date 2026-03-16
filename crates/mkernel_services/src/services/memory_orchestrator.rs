use mkernel_domain::error::KernelError;
use mkernel_domain::memory::{MemoryPermissions, MemoryRegion, VirtualAddress};
use mkernel_domain::resource::DomainId;

/// Orchestrates logical memory allocation with hardware page table updates.
///
/// Composes `MemoryManager` and `MemoryMapping` to provide high-level
/// memory operations that atomically allocate/deallocate regions **and**
/// update the hardware page tables + TLB in one call.
///
/// This trait is mutually exclusive with other orchestration traits.
pub trait MemoryOrchestrator {
    /// Allocate a memory region and map it into the hardware page tables.
    ///
    /// Sequence: allocate region via `MemoryManager` → map each page
    /// via `MemoryMapping` → flush TLB.
    fn allocate_and_map(
        &mut self,
        domain_id: DomainId,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<MemoryRegion, KernelError>;

    /// Unmap a memory region from the page tables and deallocate it.
    ///
    /// Sequence: unmap pages → flush TLB → deallocate region.
    fn unmap_and_free(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
    ) -> Result<(), KernelError>;

    /// Update permissions on an existing region in both the logical
    /// manager and the hardware page tables.
    fn update_permissions(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError>;
}
