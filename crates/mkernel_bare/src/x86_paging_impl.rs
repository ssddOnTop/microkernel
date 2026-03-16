/// x86_64 page table implementation of the `MemoryMapping` trait.
///
/// Walks/modifies real x86_64 4-level page tables and issues
/// `invlpg`/CR3-reload for TLB management.

use mkernel_domain::error::KernelError;
use mkernel_domain::memory::{MemoryPermissions, PageSize, PhysicalAddress, VirtualAddress};
use mkernel_services::hal::MemoryMapping;

use crate::frame_alloc::FRAME_ALLOC;
use crate::paging::{self, PageTable, VirtAddrIndices, ADDR_MASK, HUGE_PAGE, PRESENT};

/// Real x86_64 page table implementation.
///
/// Holds the physical address of the PML4 table. Intermediate tables
/// are allocated from the global frame allocator when needed.
pub struct X86PageTableImpl {
    pml4_phys: usize,
}

#[allow(dead_code)]
impl X86PageTableImpl {
    /// Create a new implementation using the given PML4 physical address.
    pub fn new(pml4_phys: usize) -> Self {
        Self { pml4_phys }
    }

    /// Get a mutable reference to the PML4 table.
    unsafe fn pml4(&mut self) -> &mut PageTable {
        &mut *(self.pml4_phys as *mut PageTable)
    }

    /// Walk to a specific level, optionally allocating missing tables.
    /// Returns a mutable reference to the page table at the requested level.
    unsafe fn walk_to_level(
        &mut self,
        indices: &VirtAddrIndices,
        level: usize, // 4=PML4, 3=PDPT, 2=PD, 1=PT
        allocate: bool,
    ) -> Result<&mut PageTable, KernelError> {
        let mut table = &mut *(self.pml4_phys as *mut PageTable);

        // Walk from PML4 (level 4) down to the requested level
        let idx_chain = [indices.pml4, indices.pdpt, indices.pd, indices.pt];
        // Walk from level 4 down: we need to traverse (4 - level) steps
        for step in 0..(4 - level) {
            let idx = idx_chain[step];
            if !table.is_present(idx) {
                if !allocate {
                    return Err(KernelError::InvalidAddress);
                }
                // Allocate a new page table frame
                let frame = (*(&raw mut FRAME_ALLOC))
                    .allocate_frame()
                    .ok_or(KernelError::ResourceExhausted)?;
                // Zero the new table
                let new_table = &mut *(frame.0 as *mut PageTable);
                *new_table = PageTable::new();
                // Set the entry pointing to the new table
                table.set_entry(idx, (frame.0 as u64) | PRESENT | paging::WRITABLE);
            }
            let next_phys = table.phys_addr(idx) as usize;
            table = &mut *(next_phys as *mut PageTable);
        }
        Ok(table)
    }
}

impl MemoryMapping for X86PageTableImpl {
    fn map_page(
        &mut self,
        virt: VirtualAddress,
        phys: PhysicalAddress,
        page_size: PageSize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        let flags = paging::permissions_to_flags(permissions);
        let indices = VirtAddrIndices::from_addr(virt.0);

        unsafe {
            match page_size {
                PageSize::OneGiB => {
                    // Set HUGE_PAGE at PDPT level
                    let pdpt = self.walk_to_level(&indices, 3, true)?;
                    if pdpt.is_present(indices.pdpt) {
                        return Err(KernelError::InvalidAddress); // already mapped
                    }
                    pdpt.set_entry(indices.pdpt, (phys.0 as u64) | flags | HUGE_PAGE);
                }
                PageSize::TwoMiB => {
                    // Set HUGE_PAGE at PD level
                    let pd = self.walk_to_level(&indices, 2, true)?;
                    if pd.is_present(indices.pd) {
                        return Err(KernelError::InvalidAddress); // already mapped
                    }
                    pd.set_entry(indices.pd, (phys.0 as u64) | flags | HUGE_PAGE);
                }
                PageSize::FourKiB => {
                    // Set entry at PT level
                    let pt = self.walk_to_level(&indices, 1, true)?;
                    if pt.is_present(indices.pt) {
                        return Err(KernelError::InvalidAddress); // already mapped
                    }
                    pt.set_entry(indices.pt, (phys.0 as u64) | flags);
                }
            }

            // Flush the TLB for this address
            paging::invlpg(virt.0);
        }

        Ok(())
    }

    fn unmap_page(
        &mut self,
        virt: VirtualAddress,
        page_size: PageSize,
    ) -> Result<(), KernelError> {
        let indices = VirtAddrIndices::from_addr(virt.0);

        unsafe {
            match page_size {
                PageSize::OneGiB => {
                    let pdpt = self.walk_to_level(&indices, 3, false)?;
                    if !pdpt.is_present(indices.pdpt) {
                        return Err(KernelError::InvalidAddress);
                    }
                    pdpt.set_entry(indices.pdpt, 0);
                }
                PageSize::TwoMiB => {
                    let pd = self.walk_to_level(&indices, 2, false)?;
                    if !pd.is_present(indices.pd) {
                        return Err(KernelError::InvalidAddress);
                    }
                    pd.set_entry(indices.pd, 0);
                }
                PageSize::FourKiB => {
                    let pt = self.walk_to_level(&indices, 1, false)?;
                    if !pt.is_present(indices.pt) {
                        return Err(KernelError::InvalidAddress);
                    }
                    pt.set_entry(indices.pt, 0);
                }
            }

            paging::invlpg(virt.0);
        }

        Ok(())
    }

    fn flush_tlb(&mut self, virt: VirtualAddress, size: usize) -> Result<(), KernelError> {
        unsafe {
            let page_count = (size + 4095) / 4096;
            if page_count <= 4 {
                for i in 0..page_count {
                    paging::invlpg(virt.0 + i * 4096);
                }
            } else {
                paging::flush_tlb_all();
            }
        }
        Ok(())
    }

    fn set_page_permissions(
        &mut self,
        virt: VirtualAddress,
        page_size: PageSize,
        permissions: MemoryPermissions,
    ) -> Result<(), KernelError> {
        let flags = paging::permissions_to_flags(permissions);
        let indices = VirtAddrIndices::from_addr(virt.0);

        unsafe {
            match page_size {
                PageSize::OneGiB => {
                    let pdpt = self.walk_to_level(&indices, 3, false)?;
                    if !pdpt.is_present(indices.pdpt) {
                        return Err(KernelError::InvalidAddress);
                    }
                    let phys = pdpt.entries[indices.pdpt] & ADDR_MASK;
                    pdpt.set_entry(indices.pdpt, phys | flags | HUGE_PAGE);
                }
                PageSize::TwoMiB => {
                    let pd = self.walk_to_level(&indices, 2, false)?;
                    if !pd.is_present(indices.pd) {
                        return Err(KernelError::InvalidAddress);
                    }
                    let phys = pd.entries[indices.pd] & ADDR_MASK;
                    pd.set_entry(indices.pd, phys | flags | HUGE_PAGE);
                }
                PageSize::FourKiB => {
                    let pt = self.walk_to_level(&indices, 1, false)?;
                    if !pt.is_present(indices.pt) {
                        return Err(KernelError::InvalidAddress);
                    }
                    let phys = pt.entries[indices.pt] & ADDR_MASK;
                    pt.set_entry(indices.pt, phys | flags);
                }
            }

            paging::invlpg(virt.0);
        }

        Ok(())
    }
}
