use mkernel_domain::capability::{CapabilityId, CapabilityRight, ObjectRef};
use mkernel_domain::error::KernelError;
use mkernel_services::infra::CapabilityManager;
use mkernel_services::services::CapabilityGate;

/// Concrete implementation of `CapabilityGate`.
///
/// Wraps a `CapabilityManager` to provide fail-fast permission assertions.
pub struct CapabilityGateImpl<'a, CM: CapabilityManager> {
    cap_mgr: &'a CM,
}

impl<'a, CM: CapabilityManager> CapabilityGateImpl<'a, CM> {
    pub fn new(cap_mgr: &'a CM) -> Self {
        Self { cap_mgr }
    }
}

impl<CM: CapabilityManager> CapabilityGate for CapabilityGateImpl<'_, CM> {
    fn require_permission(
        &self,
        cap_id: CapabilityId,
        right: CapabilityRight,
    ) -> Result<(), KernelError> {
        let has = self.cap_mgr.check_permission(cap_id, right)?;
        if has {
            Ok(())
        } else {
            Err(KernelError::PermissionDenied)
        }
    }

    fn require_object_access(
        &self,
        cap_id: CapabilityId,
        right: CapabilityRight,
        expected_object: ObjectRef,
    ) -> Result<(), KernelError> {
        let cap = self.cap_mgr.lookup_capability(cap_id)?;

        // Check the right is present.
        let mut has_right = false;
        for i in 0..cap.rights.len {
            if cap.rights.rights[i] == right {
                has_right = true;
                break;
            }
        }
        if !has_right {
            return Err(KernelError::PermissionDenied);
        }

        // Check the object matches.
        if cap.object != expected_object {
            return Err(KernelError::PermissionDenied);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkernel_domain::ipc::EndpointId;
    use mkernel_domain::thread::ThreadId;
    use mkernel_infra::CapabilityManagerImpl;

    #[test]
    fn require_permission_granted() {
        let mut cm = CapabilityManagerImpl::new();
        let cap = cm
            .create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(EndpointId(1)),
                &[CapabilityRight::Read, CapabilityRight::Write],
            )
            .unwrap();

        let gate = CapabilityGateImpl::new(&cm);
        assert!(gate.require_permission(cap, CapabilityRight::Read).is_ok());
        assert!(gate.require_permission(cap, CapabilityRight::Write).is_ok());
    }

    #[test]
    fn require_permission_denied() {
        let mut cm = CapabilityManagerImpl::new();
        let cap = cm
            .create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(EndpointId(1)),
                &[CapabilityRight::Read],
            )
            .unwrap();

        let gate = CapabilityGateImpl::new(&cm);
        assert_eq!(
            gate.require_permission(cap, CapabilityRight::Write),
            Err(KernelError::PermissionDenied)
        );
    }

    #[test]
    fn require_object_access_correct() {
        let mut cm = CapabilityManagerImpl::new();
        let obj = ObjectRef::Endpoint(EndpointId(42));
        let cap = cm
            .create_capability(ThreadId(1), obj, &[CapabilityRight::Read])
            .unwrap();

        let gate = CapabilityGateImpl::new(&cm);
        assert!(gate
            .require_object_access(cap, CapabilityRight::Read, obj)
            .is_ok());
    }

    #[test]
    fn require_object_access_wrong_object() {
        let mut cm = CapabilityManagerImpl::new();
        let cap = cm
            .create_capability(
                ThreadId(1),
                ObjectRef::Endpoint(EndpointId(42)),
                &[CapabilityRight::Read],
            )
            .unwrap();

        let gate = CapabilityGateImpl::new(&cm);
        assert_eq!(
            gate.require_object_access(
                cap,
                CapabilityRight::Read,
                ObjectRef::Endpoint(EndpointId(99))
            ),
            Err(KernelError::PermissionDenied)
        );
    }

    #[test]
    fn require_object_access_wrong_right() {
        let mut cm = CapabilityManagerImpl::new();
        let obj = ObjectRef::Endpoint(EndpointId(42));
        let cap = cm
            .create_capability(ThreadId(1), obj, &[CapabilityRight::Read])
            .unwrap();

        let gate = CapabilityGateImpl::new(&cm);
        assert_eq!(
            gate.require_object_access(cap, CapabilityRight::Write, obj),
            Err(KernelError::PermissionDenied)
        );
    }
}
