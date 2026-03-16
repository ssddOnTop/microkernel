use mkernel_domain::error::KernelError;
use mkernel_domain::ipc::{EndpointId, Message, WakeList};
use mkernel_domain::thread::ThreadId;

/// Manages IPC endpoints and message passing between threads.
///
/// The IPC subsystem operates independently from the scheduler and
/// thread manager. When a receive would block, it returns
/// `KernelError::WouldBlock`; the services layer is responsible for
/// coordinating with the scheduler to suspend and later resume the
/// blocked thread.
pub trait IpcSubsystem {
    /// Create a new IPC endpoint owned by the specified thread.
    fn create_endpoint(&mut self, owner: ThreadId) -> Result<EndpointId, KernelError>;

    /// Send a message to an endpoint.
    ///
    /// The message is queued at the endpoint. If the endpoint's buffer is
    /// full, returns `KernelError::ResourceExhausted`.
    fn send_message(&mut self, endpoint: EndpointId, message: Message)
        -> Result<(), KernelError>;

    /// Attempt to receive a message from an endpoint.
    ///
    /// Returns the next queued message, or `KernelError::WouldBlock` if
    /// no messages are available.
    fn receive_message(&mut self, endpoint: EndpointId) -> Result<Message, KernelError>;

    /// Destroy an endpoint, dropping any queued messages.
    fn destroy_endpoint(&mut self, endpoint: EndpointId) -> Result<(), KernelError>;

    /// Register a thread as waiting for a message on this endpoint.
    ///
    /// Called when a `receive_message` returns `WouldBlock` and the
    /// orchestration layer decides to block the thread. The IPC subsystem
    /// tracks the waiter so it can be woken when a message arrives.
    fn register_waiter(
        &mut self,
        endpoint: EndpointId,
        thread_id: ThreadId,
    ) -> Result<(), KernelError>;

    /// Return and clear the list of threads waiting on this endpoint.
    ///
    /// Called after a `send_message` to determine which blocked threads
    /// should be resumed. The orchestration layer is responsible for
    /// actually re-enqueuing them in the scheduler.
    fn wake_waiters(&mut self, endpoint: EndpointId) -> Result<WakeList, KernelError>;
}
