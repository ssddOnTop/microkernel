mod common;

use common::*;
use mkernel_domain::capability::{CapabilityRight, ObjectRef};
use mkernel_domain::error::KernelError;
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::ThreadPriority;
use mkernel_services::infra::CapabilityManager;
use mkernel_services::services::CapabilityGate;
use mkernel_kernel::CapabilityGateImpl;

/// Step 4.2: Allocate, verify, update permissions, unmap, verify cleanup.
#[test]
fn allocate_map_verify_unmap() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    // Allocate 16 KiB.
    let region = env.allocate_and_map(domain, 16384, rw()).unwrap();
    assert_eq!(region.size, 16384);
    assert!(region.virt_start.0 >= 0x0010_0000);
    assert!(region.phys_start.0 >= 0x0010_0000);
    assert!(region.permissions.read);
    assert!(region.permissions.write);

    // Update to read-only.
    env.update_permissions(region.virt_start, region.size, ro())
        .unwrap();

    // Unmap and free.
    env.unmap_and_free(region.virt_start, region.size).unwrap();

    // Second deallocation should fail.
    assert_eq!(
        env.unmap_and_free(region.virt_start, region.size),
        Err(KernelError::InvalidAddress)
    );
}

/// Step 4.3: Multiple allocations don't overlap, freeing middle one leaves others.
#[test]
fn multiple_allocations_dont_overlap() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let r1 = env.allocate_and_map(domain, 4096, rw()).unwrap();
    let r2 = env.allocate_and_map(domain, 8192, rw()).unwrap();
    let r3 = env.allocate_and_map(domain, 4096, rw()).unwrap();

    // Virtual ranges must not overlap.
    assert!(r1.virt_start.0 + r1.size <= r2.virt_start.0);
    assert!(r2.virt_start.0 + r2.size <= r3.virt_start.0);

    // Free the middle one.
    env.unmap_and_free(r2.virt_start, r2.size).unwrap();

    // r1 and r3 are still valid — we can update their permissions.
    env.update_permissions(r1.virt_start, r1.size, ro()).unwrap();
    env.update_permissions(r3.virt_start, r3.size, ro()).unwrap();

    // Clean up.
    env.unmap_and_free(r1.virt_start, r1.size).unwrap();
    env.unmap_and_free(r3.virt_start, r3.size).unwrap();
}

/// Step 4.4: Capability-gated memory access.
#[test]
fn capability_gated_memory_access() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    let (tid, _) = env
        .spawn(domain, ThreadPriority(5), 0x1000, 0x2000, CoreId(0))
        .unwrap();

    // Allocate a region.
    let region = env.allocate_and_map(domain, 4096, rw()).unwrap();

    // Create a capability for the memory region.
    let cap_id = env
        .cm
        .create_capability(
            tid,
            ObjectRef::Memory(region),
            &[CapabilityRight::Read, CapabilityRight::Write],
        )
        .unwrap();

    // Use CapabilityGate to verify access.
    {
        let gate = CapabilityGateImpl::new(&env.cm);
        assert!(gate
            .require_object_access(cap_id, CapabilityRight::Read, ObjectRef::Memory(region))
            .is_ok());
        assert!(gate
            .require_object_access(cap_id, CapabilityRight::Write, ObjectRef::Memory(region))
            .is_ok());
    }

    // Revoke and verify failure.
    env.cm.revoke_capability(cap_id).unwrap();
    {
        let gate = CapabilityGateImpl::new(&env.cm);
        assert!(gate
            .require_object_access(cap_id, CapabilityRight::Read, ObjectRef::Memory(region))
            .is_err());
    }
}

/// Step 4.5: Large allocation maps multiple pages.
#[test]
fn large_allocation_multiple_pages() {
    let mut env = TestKernelEnv::new();
    let domain = env.create_domain(16, 100_000);

    // Allocate 3 pages = 12288 bytes.
    let region = env.allocate_and_map(domain, 12288, rw()).unwrap();
    assert_eq!(region.size, 12288);

    // Verify cleanup works for multi-page.
    env.unmap_and_free(region.virt_start, region.size).unwrap();
}
