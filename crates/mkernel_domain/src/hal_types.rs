use crate::scheduling::CoreId;
use crate::thread::ThreadId;

/// Number of general-purpose registers saved in a context frame.
///
/// Sized for a typical 64-bit architecture (e.g., x86-64 has 16 GPRs).
pub const NUM_GENERAL_REGISTERS: usize = 16;

/// Hardware interrupt vector number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InterruptVector(pub u16);

/// A monotonically increasing timer tick count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimerTick(pub u64);

/// Bundled metadata about an interrupt that has been delivered.
///
/// Used by the preemption orchestrator to dispatch interrupt handling
/// with full context about which core, vector, and thread were involved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterruptContext {
    /// The interrupt vector that fired.
    pub vector: InterruptVector,
    /// The core on which the interrupt was delivered.
    pub core_id: CoreId,
    /// The thread that was executing when the interrupt arrived, if any.
    pub interrupted_thread: Option<ThreadId>,
}

/// Saved CPU context for a thread, used during context switches.
///
/// This is a platform-agnostic representation. The HAL layer will
/// map this to actual hardware register layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextFrame {
    /// Instruction pointer / program counter.
    pub program_counter: usize,
    /// Stack pointer.
    pub stack_pointer: usize,
    /// Processor status / flags register.
    pub flags: usize,
    /// General-purpose register contents.
    pub general_registers: [usize; NUM_GENERAL_REGISTERS],
}
