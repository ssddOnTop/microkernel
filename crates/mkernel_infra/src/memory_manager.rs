use mkernel_domain::error::KernelError;
use mkernel_domain::memory::{
    MemoryPermissions, MemoryRegion, PageSize, PhysicalAddress, VirtualAddress,
};
use mkernel_domain::resource::DomainId;
use mkernel_services::infra::MemoryManager;

/// Maximum number of memory regions tracked by the manager.
const MAX_REGIONS: usize = 256;

/// Page size constant for the default 4 KiB page.
const PAGE_4KIB: usize = 4096;

/// Internal tracking entry for a mapped memory region.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct RegionEntry {
    region: MemoryRegion,
    domain_id: DomainId,
}

/// Slot in the region table.
type RegionSlot = Option<RegionEntry>;

/// Concrete implementation of `MemoryManager` using a simulated address space.
///
/// Uses a bump allocator for both virtual and physical addresses. In a real
/// kernel, these would come from proper free-list allocators; here we just
/// advance a pointer to keep the implementation `no_std`-compatible.
pub struct MemoryManagerImpl {
    regions: [RegionSlot; MAX_REGIONS],
    next_virt: usize,
    next_phys: usize,
}

impl MemoryManagerImpl {
    /// Create a new memory manager with simulated address spaces.
    pub const fn new() -> Self {
        Self {
            regions: [None; MAX_REGIONS],
            // Start allocations at 1 MiB to avoid zero-address confusion.
            next_virt: 0x0010_0000,
            next_phys: 0x0010_0000,
        }
    }

    fn find_region(&self, virt_addr: VirtualAddress) -> Option<usize> {
        self.regions.iter().position(|slot| {
            matches!(slot, Some(entry) if entry.region.virt_start == virt_addr)
        })
    }

    fn find_region_containing(&self, virt_addr: VirtualAddress) -> Option<usize> {
        self.regions.iter().position(|slot| {
            if let Some(entry) = slot {
                let start = entry.region.virt_start.0;
                let end = start + entry.region.size;
                virt_addr.0 >= start && virt_addr.0 < end
            } else {
                false
            }
        })
    }

    fn find_free_slot(&self) -> Option<usize> {
        self.regions.iter().position(|slot| slot.is_none())
    }

    /// Align `value` up to `alignment`.
    fn align_up(value: usize, alignment: usize) -> usize {
        (value + alignment - 1) & !(alignment - 1)
    }
}

impl MemoryManager for MemoryManagerImpl {
    fn allocate_region(
        &mut self,
        domain_id: DomainId,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<MemoryRegion, KernelError> {
        if size == 0 {
            return Err(KernelError::InvalidArgument);
        }

        let slot_idx = self
            .find_free_slot()
            .ok_or(KernelError::ResourceExhausted)?;

        // Align size up to page boundary.
        let aligned_size = Self::align_up(size, PAGE_4KIB);

        let virt_start = VirtualAddress(Self::align_up(self.next_virt, PAGE_4KIB));
        let phys_start = PhysicalAddress(Self::align_up(self.next_phys, PAGE_4KIB));

        self.next_virt = virt_start.0 + aligned_size;
        self.next_phys = phys_start.0 + aligned_size;

        let region = MemoryRegion {
            virt_start,
            phys_start,
            size: aligned_size,
            permissions,
            page_size: PageSize::FourKiB,
        };

        self.regions[slot_idx] = Some(RegionEntry { region, domain_id });

        Ok(region)
    }

    fn deallocate_region(&mut self, virt_addr: VirtualAddress) -> Result<(), KernelError> {
        let idx = self
            .find_region(virt_addr)
            .ok_or(KernelError::InvalidAddress)?;
        self.regions[idx] = None;
        Ok(())
    }

    fn map_region(
        &mut self,
        domain_id: DomainId,
        virt_addr: VirtualAddress,
        phys_addr: PhysicalAddress,
        size: usize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        if size == 0 {
            return Err(KernelError::InvalidArgument);
        }

        let slot_idx = self
            .find_free_slot()
            .ok_or(KernelError::ResourceExhausted)?;

        let region = MemoryRegion {
            virt_start: virt_addr,
            phys_start: phys_addr,
            size,
            permissions,
            page_size: PageSize::FourKiB,
        };

        self.regions[slot_idx] = Some(RegionEntry { region, domain_id });
        Ok(())
    }

    fn unmap_region(
        &mut self,
        virt_addr: VirtualAddress,
        _size: usize,
    ) -> Result<(), KernelError> {
        let idx = self
            .find_region(virt_addr)
            .ok_or(KernelError::InvalidAddress)?;
        self.regions[idx] = None;
        Ok(())
    }

    fn set_permissions(
        &mut self,
        virt_addr: VirtualAddress,
        _size: usize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        let idx = self
            .find_region_containing(virt_addr)
            .ok_or(KernelError::InvalidAddress)?;
        self.regions[idx].as_mut().unwrap().region.permissions = permissions;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rw_perms() -> MemoryPermissions {
        MemoryPermissions {
            read: true,
            write: true,
            execute: false,
        }
    }

    #[test]
    fn allocate_and_deallocate() {
        let mut mgr = MemoryManagerImpl::new();
        let region = mgr.allocate_region(DomainId(1), 8192, rw_perms()).unwrap();
        assert_eq!(region.size, 8192);
        assert!(region.virt_start.0 >= 0x0010_0000);
        assert!(region.phys_start.0 >= 0x0010_0000);

        mgr.deallocate_region(region.virt_start).unwrap();
        // Deallocating again should fail.
        assert_eq!(
            mgr.deallocate_region(region.virt_start),
            Err(KernelError::InvalidAddress)
        );
    }

    #[test]
    fn allocate_aligns_up() {
        let mut mgr = MemoryManagerImpl::new();
        // Request 100 bytes, should get 4096 (one page).
        let region = mgr.allocate_region(DomainId(1), 100, rw_perms()).unwrap();
        assert_eq!(region.size, PAGE_4KIB);
    }

    #[test]
    fn map_and_unmap() {
        let mut mgr = MemoryManagerImpl::new();
        mgr.map_region(
            DomainId(1),
            VirtualAddress(0x4000_0000),
            PhysicalAddress(0x8000_0000),
            4096,
            rw_perms(),
        )
        .unwrap();

        mgr.unmap_region(VirtualAddress(0x4000_0000), 4096).unwrap();
        assert_eq!(
            mgr.unmap_region(VirtualAddress(0x4000_0000), 4096),
            Err(KernelError::InvalidAddress)
        );
    }

    #[test]
    fn set_permissions_on_allocated() {
        let mut mgr = MemoryManagerImpl::new();
        let region = mgr.allocate_region(DomainId(1), 4096, rw_perms()).unwrap();

        let ro = MemoryPermissions {
            read: true,
            write: false,
            execute: false,
        };
        mgr.set_permissions(region.virt_start, 4096, ro).unwrap();
    }

    #[test]
    fn set_permissions_on_invalid_address() {
        let mut mgr = MemoryManagerImpl::new();
        assert_eq!(
            mgr.set_permissions(VirtualAddress(0xDEAD), 4096, rw_perms()),
            Err(KernelError::InvalidAddress)
        );
    }

    #[test]
    fn zero_size_rejected() {
        let mut mgr = MemoryManagerImpl::new();
        assert_eq!(
            mgr.allocate_region(DomainId(1), 0, rw_perms()),
            Err(KernelError::InvalidArgument)
        );
    }

    #[test]
    fn consecutive_allocations_dont_overlap() {
        let mut mgr = MemoryManagerImpl::new();
        let r1 = mgr.allocate_region(DomainId(1), 4096, rw_perms()).unwrap();
        let r2 = mgr.allocate_region(DomainId(1), 4096, rw_perms()).unwrap();

        assert!(r1.virt_start.0 + r1.size <= r2.virt_start.0);
        assert!(r1.phys_start.0 + r1.size <= r2.phys_start.0);
    }
}
