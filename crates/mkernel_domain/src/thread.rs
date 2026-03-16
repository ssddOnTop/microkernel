use crate::ipc::EndpointId;
use crate::resource::DomainId;
use crate::scheduling::CoreId;

/// Unique identifier for a thread within the kernel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThreadId(pub u64);

/// Priority level for thread scheduling (0 = lowest, 255 = highest).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ThreadPriority(pub u8);

/// The execution state of a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadState {
    /// The thread is eligible for scheduling.
    Ready,
    /// The thread is currently executing on a core.
    Running,
    /// The thread is waiting for an event (e.g., IPC receive).
    Blocked,
    /// The thread has been explicitly suspended.
    Suspended,
    /// The thread has finished execution and awaits cleanup.
    Terminated,
}

/// Describes the reason a thread is in the `Blocked` state.
///
/// Used by the orchestration layer to determine which event will
/// unblock the thread (e.g., message arrival on a specific endpoint).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockedReason {
    /// Blocked waiting to receive a message on this endpoint.
    IpcReceive(EndpointId),
    /// Blocked waiting for buffer space to send on this endpoint.
    IpcSend(EndpointId),
    /// Blocked for a reason not categorised above.
    Other,
}

/// Core domain type representing a thread in the microkernel.
///
/// Contains only identity and state information. No behaviour is defined here;
/// all operations on threads are performed through the `ThreadManager` trait
/// in the services layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thread {
    pub id: ThreadId,
    pub state: ThreadState,
    pub priority: ThreadPriority,
    /// The resource domain this thread belongs to.
    pub domain_id: DomainId,
    /// The core this thread is currently assigned to, if any.
    pub core_affinity: Option<CoreId>,
    /// If the thread is `Blocked`, the reason why. `None` otherwise.
    pub blocked_reason: Option<BlockedReason>,
}
