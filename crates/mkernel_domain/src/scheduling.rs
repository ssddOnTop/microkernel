use crate::thread::ThreadId;

/// Identifies a specific CPU core in an SMP system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CoreId(pub u32);

/// A time quantum expressed in microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimeSlice(pub u64);

/// The result of a scheduler tick, indicating what the core should do next.
///
/// Replaces a bare `Option<ThreadId>` to clearly distinguish between
/// "keep running the current thread", "switch to another thread", and
/// "no runnable threads — idle the core".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreemptionAction {
    /// The current thread should continue running.
    Continue,
    /// The core should switch to the specified thread.
    SwitchTo(ThreadId),
    /// No runnable threads remain on this core; it should idle.
    Idle,
}

/// Scheduling algorithm to use for a core or domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulingPolicy {
    /// Each thread receives an equal, rotating time slice.
    RoundRobin,
    /// Threads are scheduled strictly by priority.
    Priority,
    /// First-in, first-out: threads run to completion or voluntary yield.
    Fifo,
}
