use mkernel_domain::error::KernelError;
use mkernel_domain::memory::{MemoryPermissions, MemoryRegion, PageSize, VirtualAddress};
use mkernel_domain::resource::DomainId;
use mkernel_services::hal::MemoryMapping;
use mkernel_services::infra::MemoryManager;
use mkernel_services::services::MemoryOrchestrator;

/// Size of a 4 KiB page.
const PAGE_4KIB: usize = 4096;

/// Concrete implementation of `MemoryOrchestrator`.
///
/// Composes `MemoryManager` (logical allocation) and `MemoryMapping`
/// (hardware page tables) into atomic operations.
pub struct MemoryOrchestratorImpl<'a, MM: MemoryManager, MP: MemoryMapping> {
    mem_mgr: &'a mut MM,
    mem_map: &'a mut MP,
}

impl<'a, MM: MemoryManager, MP: MemoryMapping> MemoryOrchestratorImpl<'a, MM, MP> {
    pub fn new(mem_mgr: &'a mut MM, mem_map: &'a mut MP) -> Self {
        Self { mem_mgr, mem_map }
    }
}

/// Return the page size in bytes for a `PageSize` variant.
fn page_size_bytes(ps: PageSize) -> usize {
    match ps {
        PageSize::FourKiB => 4096,
        PageSize::TwoMiB => 2 * 1024 * 1024,
        PageSize::OneGiB => 1024 * 1024 * 1024,
    }
}

impl<MM: MemoryManager, MP: MemoryMapping> MemoryOrchestrator
    for MemoryOrchestratorImpl<'_, MM, MP>
{
    fn allocate_and_map(
        &mut self,
        domain_id: DomainId,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<MemoryRegion, KernelError> {
        // 1. Allocate the region logically.
        let region = self.mem_mgr.allocate_region(domain_id, size, permissions)?;

        // 2. Map each page into the hardware page tables.
        let ps_bytes = page_size_bytes(region.page_size);
        let mut offset = 0;
        while offset < region.size {
            let virt = VirtualAddress(region.virt_start.0 + offset);
            let phys = mkernel_domain::memory::PhysicalAddress(region.phys_start.0 + offset);
            if let Err(e) = self
                .mem_map
                .map_page(virt, phys, region.page_size, permissions)
            {
                // Best-effort cleanup: unmap pages mapped so far.
                let mut cleanup_offset = 0;
                while cleanup_offset < offset {
                    let cleanup_virt = VirtualAddress(region.virt_start.0 + cleanup_offset);
                    let _ = self.mem_map.unmap_page(cleanup_virt, region.page_size);
                    cleanup_offset += ps_bytes;
                }
                let _ = self.mem_mgr.deallocate_region(region.virt_start);
                return Err(e);
            }
            offset += ps_bytes;
        }

        // 3. Flush TLB for the new range.
        self.mem_map.flush_tlb(region.virt_start, region.size)?;

        Ok(region)
    }

    fn unmap_and_free(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
    ) -> Result<(), KernelError> {
        // Unmap each 4 KiB page.
        let mut offset = 0;
        while offset < size {
            let virt = VirtualAddress(virt_addr.0 + offset);
            // Ignore errors on individual unmap (page may not have been mapped).
            let _ = self.mem_map.unmap_page(virt, PageSize::FourKiB);
            offset += PAGE_4KIB;
        }

        // Flush TLB.
        self.mem_map.flush_tlb(virt_addr, size)?;

        // Deallocate the logical region.
        self.mem_mgr.deallocate_region(virt_addr)?;

        Ok(())
    }

    fn update_permissions(
        &mut self,
        virt_addr: VirtualAddress,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        // Update in the logical manager.
        self.mem_mgr
            .set_permissions(virt_addr, size, permissions)?;

        // Update each page in hardware.
        let mut offset = 0;
        while offset < size {
            let virt = VirtualAddress(virt_addr.0 + offset);
            self.mem_map
                .set_page_permissions(virt, PageSize::FourKiB, permissions)?;
            offset += PAGE_4KIB;
        }

        // Flush TLB.
        self.mem_map.flush_tlb(virt_addr, size)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkernel_hal::MemoryMappingImpl;
    use mkernel_infra::MemoryManagerImpl;

    fn rw() -> MemoryPermissions {
        MemoryPermissions {
            read: true,
            write: true,
            execute: false,
        }
    }

    #[test]
    fn allocate_and_map_then_free() {
        let mut mm = MemoryManagerImpl::new();
        let mut mp = MemoryMappingImpl::new();
        let mut orch = MemoryOrchestratorImpl::new(&mut mm, &mut mp);

        let region = orch
            .allocate_and_map(DomainId(1), 8192, rw())
            .unwrap();
        assert_eq!(region.size, 8192);

        orch.unmap_and_free(region.virt_start, region.size)
            .unwrap();
    }

    #[test]
    fn update_permissions_works() {
        let mut mm = MemoryManagerImpl::new();
        let mut mp = MemoryMappingImpl::new();
        let mut orch = MemoryOrchestratorImpl::new(&mut mm, &mut mp);

        let region = orch
            .allocate_and_map(DomainId(1), 4096, rw())
            .unwrap();

        let ro = MemoryPermissions {
            read: true,
            write: false,
            execute: false,
        };
        orch.update_permissions(region.virt_start, region.size, ro)
            .unwrap();
    }

    #[test]
    fn unmap_invalid_address_fails() {
        let mut mm = MemoryManagerImpl::new();
        let mut mp = MemoryMappingImpl::new();
        let mut orch = MemoryOrchestratorImpl::new(&mut mm, &mut mp);

        // No region allocated, deallocate should fail.
        assert_eq!(
            orch.unmap_and_free(VirtualAddress(0xDEAD), 4096),
            Err(KernelError::InvalidAddress)
        );
    }
}
