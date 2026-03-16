use mkernel_domain::error::KernelError;
use mkernel_domain::memory::{MemoryPermissions, PageSize, PhysicalAddress, VirtualAddress};
use mkernel_services::hal::MemoryMapping;

/// Maximum number of page table entries the simulated mapper can hold.
const MAX_PAGE_ENTRIES: usize = 1024;

/// A single page table entry.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct PageEntry {
    virt_addr: VirtualAddress,
    phys_addr: PhysicalAddress,
    page_size: PageSize,
    permissions: MemoryPermissions,
}

/// Slot in the page table.
type PageSlot = Option<PageEntry>;

/// Simulated memory mapping implementation for development and testing.
///
/// In a real kernel, this would manipulate hardware page tables (e.g.,
/// x86-64 4-level paging). Here we maintain a flat table of virtual-to-
/// physical mappings.
pub struct MemoryMappingImpl {
    entries: [PageSlot; MAX_PAGE_ENTRIES],
}

impl MemoryMappingImpl {
    /// Create a new, empty page table.
    pub const fn new() -> Self {
        Self {
            entries: [None; MAX_PAGE_ENTRIES],
        }
    }

    fn find_entry(&self, virt_addr: VirtualAddress) -> Option<usize> {
        self.entries
            .iter()
            .position(|slot| matches!(slot, Some(e) if e.virt_addr == virt_addr))
    }

    fn find_free_slot(&self) -> Option<usize> {
        self.entries.iter().position(|slot| slot.is_none())
    }
}

impl MemoryMapping for MemoryMappingImpl {
    fn map_page(
        &mut self,
        virt_addr: VirtualAddress,
        phys_addr: PhysicalAddress,
        page_size: PageSize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        // Check for existing mapping at this address.
        if self.find_entry(virt_addr).is_some() {
            return Err(KernelError::InvalidArgument);
        }

        let idx = self
            .find_free_slot()
            .ok_or(KernelError::ResourceExhausted)?;

        self.entries[idx] = Some(PageEntry {
            virt_addr,
            phys_addr,
            page_size,
            permissions,
        });
        Ok(())
    }

    fn unmap_page(
        &mut self,
        virt_addr: VirtualAddress,
        _page_size: PageSize,
    ) -> Result<(), KernelError> {
        let idx = self
            .find_entry(virt_addr)
            .ok_or(KernelError::InvalidAddress)?;
        self.entries[idx] = None;
        Ok(())
    }

    fn flush_tlb(
        &mut self,
        _virt_addr: VirtualAddress,
        _size: usize,
    ) -> Result<(), KernelError> {
        // In a simulated environment, TLB flush is a no-op.
        // A real implementation would issue INVLPG or full TLB invalidation.
        Ok(())
    }

    fn set_page_permissions(
        &mut self,
        virt_addr: VirtualAddress,
        _page_size: PageSize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        let idx = self
            .find_entry(virt_addr)
            .ok_or(KernelError::InvalidAddress)?;
        self.entries[idx].as_mut().unwrap().permissions = permissions;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rw() -> MemoryPermissions {
        MemoryPermissions {
            read: true,
            write: true,
            execute: false,
        }
    }

    #[test]
    fn map_and_unmap_page() {
        let mut mm = MemoryMappingImpl::new();
        mm.map_page(
            VirtualAddress(0x1000),
            PhysicalAddress(0x2000),
            PageSize::FourKiB,
            rw(),
        )
        .unwrap();

        mm.unmap_page(VirtualAddress(0x1000), PageSize::FourKiB)
            .unwrap();

        // Unmapping again should fail.
        assert_eq!(
            mm.unmap_page(VirtualAddress(0x1000), PageSize::FourKiB),
            Err(KernelError::InvalidAddress)
        );
    }

    #[test]
    fn duplicate_mapping_rejected() {
        let mut mm = MemoryMappingImpl::new();
        mm.map_page(
            VirtualAddress(0x1000),
            PhysicalAddress(0x2000),
            PageSize::FourKiB,
            rw(),
        )
        .unwrap();

        assert_eq!(
            mm.map_page(
                VirtualAddress(0x1000),
                PhysicalAddress(0x3000),
                PageSize::FourKiB,
                rw(),
            ),
            Err(KernelError::InvalidArgument)
        );
    }

    #[test]
    fn set_page_permissions() {
        let mut mm = MemoryMappingImpl::new();
        mm.map_page(
            VirtualAddress(0x1000),
            PhysicalAddress(0x2000),
            PageSize::FourKiB,
            rw(),
        )
        .unwrap();

        let ro = MemoryPermissions {
            read: true,
            write: false,
            execute: false,
        };
        mm.set_page_permissions(VirtualAddress(0x1000), PageSize::FourKiB, ro)
            .unwrap();
    }

    #[test]
    fn permissions_on_unmapped_fails() {
        let mut mm = MemoryMappingImpl::new();
        assert_eq!(
            mm.set_page_permissions(VirtualAddress(0xDEAD), PageSize::FourKiB, rw()),
            Err(KernelError::InvalidAddress)
        );
    }

    #[test]
    fn flush_tlb_is_noop() {
        let mut mm = MemoryMappingImpl::new();
        mm.flush_tlb(VirtualAddress(0x1000), 4096).unwrap();
    }
}
