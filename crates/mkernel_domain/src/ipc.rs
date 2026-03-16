use crate::thread::ThreadId;

/// Unique identifier for an IPC endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EndpointId(pub u64);

/// Maximum size (in bytes) of an IPC message payload.
///
/// Kept small to ensure messages fit within kernel-managed buffers without
/// heap allocation.
pub const MAX_MESSAGE_PAYLOAD: usize = 256;

/// Header metadata for an IPC message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageHeader {
    /// Thread that sent the message.
    pub sender: ThreadId,
    /// Endpoint the message was sent to.
    pub receiver: EndpointId,
    /// Application-defined label used to classify the message.
    pub label: u64,
}

/// Fixed-size payload buffer for an IPC message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessagePayload {
    pub data: [u8; MAX_MESSAGE_PAYLOAD],
    /// Number of valid bytes in `data`.
    pub len: usize,
}

/// A complete IPC message consisting of a header and payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub header: MessageHeader,
    pub payload: MessagePayload,
}

/// Maximum number of threads that can be waiting on a single endpoint.
pub const MAX_WAITERS: usize = 16;

/// A fixed-size list of threads to be woken after a message arrives.
///
/// Returned by `IpcSubsystem::wake_waiters`. The first `len` entries
/// in `threads` are valid; the rest are undefined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeList {
    pub threads: [ThreadId; MAX_WAITERS],
    /// Number of valid thread entries.
    pub len: usize,
}
