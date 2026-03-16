use mkernel_domain::capability::{CapabilityId, CapabilityRight, ObjectRef};
use mkernel_domain::error::KernelError;

/// Provides uniform capability-check helpers.
///
/// Wraps `CapabilityManager` to offer ergonomic, fail-fast permission
/// verification that other orchestration logic can rely on.
///
/// This trait is mutually exclusive with other orchestration traits.
pub trait CapabilityGate {
    /// Assert that a capability grants a specific right.
    ///
    /// Returns `Ok(())` if the capability holds the requested right,
    /// or `Err(KernelError::PermissionDenied)` otherwise.
    fn require_permission(
        &self,
        cap_id: CapabilityId,
        right: CapabilityRight,
    ) -> Result<(), KernelError>;

    /// Assert that a capability grants a right **and** refers to a
    /// specific kernel object.
    ///
    /// Returns `Ok(())` if both conditions hold, or
    /// `Err(KernelError::PermissionDenied)` if either fails.
    fn require_object_access(
        &self,
        cap_id: CapabilityId,
        right: CapabilityRight,
        expected_object: ObjectRef,
    ) -> Result<(), KernelError>;
}
