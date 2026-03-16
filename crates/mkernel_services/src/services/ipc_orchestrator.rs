use mkernel_domain::capability::CapabilityId;
use mkernel_domain::error::KernelError;
use mkernel_domain::ipc::{EndpointId, Message};
use mkernel_domain::scheduling::CoreId;
use mkernel_domain::thread::ThreadId;

/// Orchestrates capability-checked, blocking IPC operations.
///
/// Composes `IpcSubsystem`, `ThreadManager`, `Scheduler`, and
/// `CapabilityManager` to provide high-level IPC operations that:
///
/// - Verify the caller holds a capability with the required rights
///   before touching the endpoint.
/// - Implement blocking semantics by suspending the calling thread
///   when no message is available and resuming it when one arrives.
///
/// This trait is mutually exclusive with other orchestration traits.
pub trait IpcOrchestrator {
    /// Send a message to an endpoint with capability checking.
    ///
    /// Verifies the caller holds `Write` permission on the endpoint
    /// via `cap_id`, then sends the message. Any threads blocked
    /// waiting to receive on this endpoint are woken and re-enqueued.
    fn blocking_send(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        message: Message,
    ) -> Result<(), KernelError>;

    /// Receive a message from an endpoint with blocking semantics.
    ///
    /// Verifies the caller holds `Read` permission on the endpoint
    /// via `cap_id`. If a message is available, returns it immediately.
    /// If not, the caller is suspended: removed from the scheduler,
    /// marked as blocked with `BlockedReason::IpcReceive`, and
    /// registered as a waiter on the endpoint. The caller will be
    /// resumed when a message arrives.
    ///
    /// Returns `KernelError::WouldBlock` to signal that the calling
    /// thread has been suspended and should not be scheduled.
    fn blocking_receive(
        &mut self,
        caller: ThreadId,
        cap_id: CapabilityId,
        endpoint: EndpointId,
        core_id: CoreId,
    ) -> Result<Message, KernelError>;

    /// Create a new IPC endpoint and automatically grant a capability.
    ///
    /// Returns both the new endpoint identifier and the capability
    /// granting full access (Read + Write) to the owner.
    fn create_endpoint_with_cap(
        &mut self,
        owner: ThreadId,
    ) -> Result<(EndpointId, CapabilityId), KernelError>;

    /// Wake all threads waiting on an endpoint and re-enqueue them.
    ///
    /// Called internally after a message is sent. Clears the waiter
    /// list for the endpoint and enqueues each waiter back into the
    /// scheduler.
    fn notify_arrival(&mut self, endpoint: EndpointId) -> Result<(), KernelError>;
}
