use mkernel_domain::capability::{
    Capability, CapabilityId, CapabilityRight, CapabilityRights, ObjectRef, MAX_CAPABILITY_RIGHTS,
};
use mkernel_domain::error::KernelError;
use mkernel_domain::thread::ThreadId;
use mkernel_services::infra::CapabilityManager;

/// Maximum number of capabilities the system can track.
const MAX_CAPABILITIES: usize = 512;

/// Slot in the capability table: `None` means the slot is free.
type CapSlot = Option<Capability>;

/// Concrete implementation of `CapabilityManager` using a fixed-size table.
///
/// Capabilities are stored in a flat array with linear-scan lookup.
/// The `next_id` counter monotonically increases to prevent ID reuse
/// after revocation.
pub struct CapabilityManagerImpl {
    capabilities: [CapSlot; MAX_CAPABILITIES],
    next_id: u64,
}

impl CapabilityManagerImpl {
    /// Create an empty capability manager.
    pub const fn new() -> Self {
        Self {
            capabilities: [None; MAX_CAPABILITIES],
            next_id: 1,
        }
    }

    /// Find the slot index for a given `CapabilityId`.
    fn find_slot(&self, cap_id: CapabilityId) -> Option<usize> {
        self.capabilities
            .iter()
            .position(|slot| matches!(slot, Some(c) if c.id == cap_id))
    }

    /// Find a free slot index.
    fn find_free_slot(&self) -> Option<usize> {
        self.capabilities.iter().position(|slot| slot.is_none())
    }

    /// Build a `CapabilityRights` from a slice of rights.
    fn make_rights(rights: &[CapabilityRight]) -> Result<CapabilityRights, KernelError> {
        if rights.len() > MAX_CAPABILITY_RIGHTS {
            return Err(KernelError::InvalidArgument);
        }
        let mut arr = [CapabilityRight::Read; MAX_CAPABILITY_RIGHTS];
        for (i, &r) in rights.iter().enumerate() {
            arr[i] = r;
        }
        Ok(CapabilityRights {
            rights: arr,
            len: rights.len(),
        })
    }
}

impl CapabilityManager for CapabilityManagerImpl {
    fn create_capability(
        &mut self,
        owner: ThreadId,
        object: ObjectRef,
        rights: &[CapabilityRight],
    ) -> Result<CapabilityId, KernelError> {
        let slot_idx = self
            .find_free_slot()
            .ok_or(KernelError::ResourceExhausted)?;
        let cap_rights = Self::make_rights(rights)?;

        let id = CapabilityId(self.next_id);
        self.next_id += 1;

        self.capabilities[slot_idx] = Some(Capability {
            id,
            object,
            rights: cap_rights,
            owner,
        });

        Ok(id)
    }

    fn revoke_capability(&mut self, cap_id: CapabilityId) -> Result<(), KernelError> {
        let idx = self
            .find_slot(cap_id)
            .ok_or(KernelError::InvalidCapability)?;
        self.capabilities[idx] = None;
        Ok(())
    }

    fn check_permission(
        &self,
        cap_id: CapabilityId,
        right: CapabilityRight,
    ) -> Result<bool, KernelError> {
        let idx = self
            .find_slot(cap_id)
            .ok_or(KernelError::InvalidCapability)?;
        let cap = self.capabilities[idx].unwrap();

        for i in 0..cap.rights.len {
            if cap.rights.rights[i] == right {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn lookup_capability(&self, cap_id: CapabilityId) -> Result<Capability, KernelError> {
        let idx = self
            .find_slot(cap_id)
            .ok_or(KernelError::InvalidCapability)?;
        Ok(self.capabilities[idx].unwrap())
    }

    fn grant_capability(
        &mut self,
        cap_id: CapabilityId,
        target: ThreadId,
    ) -> Result<CapabilityId, KernelError> {
        // Look up the source capability.
        let idx = self
            .find_slot(cap_id)
            .ok_or(KernelError::InvalidCapability)?;
        let source = self.capabilities[idx].unwrap();

        // Check that the source has the Grant right.
        let has_grant = (0..source.rights.len)
            .any(|i| source.rights.rights[i] == CapabilityRight::Grant);
        if !has_grant {
            return Err(KernelError::PermissionDenied);
        }

        // Create a copy with the target as owner.
        let new_slot = self
            .find_free_slot()
            .ok_or(KernelError::ResourceExhausted)?;
        let new_id = CapabilityId(self.next_id);
        self.next_id += 1;

        self.capabilities[new_slot] = Some(Capability {
            id: new_id,
            object: source.object,
            rights: source.rights,
            owner: target,
        });

        Ok(new_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkernel_domain::ipc::EndpointId;

    #[test]
    fn create_and_lookup() {
        let mut mgr = CapabilityManagerImpl::new();
        let rights = [CapabilityRight::Read, CapabilityRight::Write];
        let object = ObjectRef::Endpoint(EndpointId(10));
        let cap_id = mgr
            .create_capability(ThreadId(1), object, &rights)
            .unwrap();

        let cap = mgr.lookup_capability(cap_id).unwrap();
        assert_eq!(cap.owner, ThreadId(1));
        assert_eq!(cap.object, object);
        assert_eq!(cap.rights.len, 2);
    }

    #[test]
    fn check_permission_present() {
        let mut mgr = CapabilityManagerImpl::new();
        let cap_id = mgr
            .create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(EndpointId(1)),
                &[CapabilityRight::Read],
            )
            .unwrap();

        assert!(mgr.check_permission(cap_id, CapabilityRight::Read).unwrap());
        assert!(!mgr.check_permission(cap_id, CapabilityRight::Write).unwrap());
    }

    #[test]
    fn revoke_makes_invalid() {
        let mut mgr = CapabilityManagerImpl::new();
        let cap_id = mgr
            .create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(EndpointId(1)),
                &[CapabilityRight::Read],
            )
            .unwrap();

        mgr.revoke_capability(cap_id).unwrap();
        assert_eq!(
            mgr.lookup_capability(cap_id),
            Err(KernelError::InvalidCapability)
        );
    }

    #[test]
    fn grant_requires_grant_right() {
        let mut mgr = CapabilityManagerImpl::new();
        // No Grant right.
        let cap_id = mgr
            .create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(EndpointId(1)),
                &[CapabilityRight::Read],
            )
            .unwrap();

        assert_eq!(
            mgr.grant_capability(cap_id, ThreadId(2)),
            Err(KernelError::PermissionDenied)
        );
    }

    #[test]
    fn grant_with_grant_right_succeeds() {
        let mut mgr = CapabilityManagerImpl::new();
        let cap_id = mgr
            .create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(EndpointId(1)),
                &[CapabilityRight::Read, CapabilityRight::Grant],
            )
            .unwrap();

        let new_id = mgr.grant_capability(cap_id, ThreadId(2)).unwrap();
        let new_cap = mgr.lookup_capability(new_id).unwrap();
        assert_eq!(new_cap.owner, ThreadId(2));
        assert_ne!(new_id, cap_id);
    }

    #[test]
    fn too_many_rights_rejected() {
        let mut mgr = CapabilityManagerImpl::new();
        let rights = [CapabilityRight::Read; MAX_CAPABILITY_RIGHTS + 1];
        assert_eq!(
            mgr.create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(EndpointId(1)),
                &rights,
            ),
            Err(KernelError::InvalidArgument)
        );
    }
}
