use mkernel_domain::capability::{Capability, CapabilityId, CapabilityRight, ObjectRef};
use mkernel_domain::error::KernelError;
use mkernel_domain::thread::ThreadId;

/// Manages capability-based access control for kernel objects.
///
/// Capabilities are unforgeable tokens that bind a set of rights to a
/// specific kernel object. This trait handles creation, lookup, granting,
/// and revocation of capabilities independently of other subsystems.
pub trait CapabilityManager {
    /// Create a new capability granting the specified rights on an object
    /// and assign it to the given owner.
    fn create_capability(
        &mut self,
        owner: ThreadId,
        object: ObjectRef,
        rights: &[CapabilityRight],
    ) -> Result<CapabilityId, KernelError>;

    /// Revoke (destroy) a capability, removing it from the system.
    fn revoke_capability(&mut self, cap_id: CapabilityId) -> Result<(), KernelError>;

    /// Check whether a capability grants a specific right.
    fn check_permission(
        &self,
        cap_id: CapabilityId,
        right: CapabilityRight,
    ) -> Result<bool, KernelError>;

    /// Retrieve the full capability descriptor.
    fn lookup_capability(&self, cap_id: CapabilityId) -> Result<Capability, KernelError>;

    /// Grant (copy) a capability to another thread, subject to the
    /// original capability holding the `Grant` right.
    fn grant_capability(
        &mut self,
        cap_id: CapabilityId,
        target: ThreadId,
    ) -> Result<CapabilityId, KernelError>;
}
