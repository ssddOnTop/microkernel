use crate::ipc::EndpointId;
use crate::memory::MemoryRegion;
use crate::resource::DomainId;
use crate::thread::ThreadId;

/// Unique identifier for a capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CapabilityId(pub u64);

/// Permission flags that a capability may grant on a kernel object.
///
/// Represented as individual variants rather than bitflags to stay `no_std`
/// without external crate dependencies. A capability holds a *set* of these
/// rights (stored as a fixed-size array of booleans in [`Capability`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityRight {
    Read,
    Write,
    Execute,
    /// Allows the holder to grant this capability to another context.
    Grant,
    /// Allows the holder to revoke this capability.
    Revoke,
}

/// The maximum number of distinct rights a single capability can hold.
pub const MAX_CAPABILITY_RIGHTS: usize = 8;

/// A set of capability rights stored in a fixed-size array.
///
/// The first `len` entries in `rights` are valid; the rest are undefined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityRights {
    pub rights: [CapabilityRight; MAX_CAPABILITY_RIGHTS],
    pub len: usize,
}

/// Describes which kernel object a capability refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectRef {
    Thread(ThreadId),
    Endpoint(EndpointId),
    Domain(DomainId),
    Memory(MemoryRegion),
}

/// A capability binding a set of rights to a specific kernel object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability {
    pub id: CapabilityId,
    /// The kernel object this capability governs.
    pub object: ObjectRef,
    /// The rights granted by this capability.
    pub rights: CapabilityRights,
    /// The thread that owns (holds) this capability.
    pub owner: ThreadId,
}
