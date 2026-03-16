use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::TimerTick;
use mkernel_domain::scheduling::CoreId;
use mkernel_services::hal::Timer;

/// Maximum number of cores with independent timers.
const MAX_CORES: usize = 16;

/// Per-core timer state.
#[derive(Debug, Clone, Copy)]
struct CoreTimer {
    initialized: bool,
    deadline: TimerTick,
    pending_interrupt: bool,
}

impl CoreTimer {
    const fn new() -> Self {
        Self {
            initialized: false,
            deadline: TimerTick(0),
            pending_interrupt: false,
        }
    }
}

/// Simulated timer implementation for development and testing.
///
/// Maintains a global monotonic tick counter and per-core deadline state.
/// In a real kernel, this would program hardware timer registers; here we
/// use a software counter that is advanced by calling `advance_tick`.
pub struct TimerImpl {
    cores: [CoreTimer; MAX_CORES],
    global_tick: u64,
}

impl TimerImpl {
    /// Create a new simulated timer.
    pub const fn new() -> Self {
        Self {
            cores: [CoreTimer::new(); MAX_CORES],
            global_tick: 0,
        }
    }

    /// Advance the global tick counter by one and fire deadline interrupts
    /// on any core whose deadline has been reached.
    ///
    /// Returns the new tick value.
    pub fn advance_tick(&mut self) -> u64 {
        self.global_tick += 1;
        let tick = self.global_tick;
        for core in self.cores.iter_mut() {
            if core.initialized && core.deadline.0 > 0 && tick >= core.deadline.0 {
                core.pending_interrupt = true;
            }
        }
        tick
    }

    fn core_idx(core_id: CoreId) -> Result<usize, KernelError> {
        let idx = core_id.0 as usize;
        if idx >= MAX_CORES {
            Err(KernelError::InvalidArgument)
        } else {
            Ok(idx)
        }
    }
}

impl Timer for TimerImpl {
    fn init(&mut self, core_id: CoreId) -> Result<(), KernelError> {
        let idx = Self::core_idx(core_id)?;
        self.cores[idx].initialized = true;
        self.cores[idx].deadline = TimerTick(0);
        self.cores[idx].pending_interrupt = false;
        Ok(())
    }

    fn set_deadline(
        &mut self,
        core_id: CoreId,
        deadline: TimerTick,
    ) -> Result<(), KernelError> {
        let idx = Self::core_idx(core_id)?;
        if !self.cores[idx].initialized {
            return Err(KernelError::InvalidArgument);
        }
        self.cores[idx].deadline = deadline;
        Ok(())
    }

    fn current_tick(&self) -> Result<TimerTick, KernelError> {
        Ok(TimerTick(self.global_tick))
    }

    fn acknowledge_interrupt(&mut self, core_id: CoreId) -> Result<(), KernelError> {
        let idx = Self::core_idx(core_id)?;
        if !self.cores[idx].initialized {
            return Err(KernelError::InvalidArgument);
        }
        self.cores[idx].pending_interrupt = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_and_read_tick() {
        let mut timer = TimerImpl::new();
        timer.init(CoreId(0)).unwrap();
        assert_eq!(timer.current_tick().unwrap(), TimerTick(0));
    }

    #[test]
    fn advance_tick_increments() {
        let mut timer = TimerImpl::new();
        timer.init(CoreId(0)).unwrap();
        timer.advance_tick();
        timer.advance_tick();
        assert_eq!(timer.current_tick().unwrap(), TimerTick(2));
    }

    #[test]
    fn deadline_fires_interrupt() {
        let mut timer = TimerImpl::new();
        timer.init(CoreId(0)).unwrap();
        timer.set_deadline(CoreId(0), TimerTick(3)).unwrap();

        timer.advance_tick(); // tick 1
        assert!(!timer.cores[0].pending_interrupt);

        timer.advance_tick(); // tick 2
        assert!(!timer.cores[0].pending_interrupt);

        timer.advance_tick(); // tick 3 — deadline reached
        assert!(timer.cores[0].pending_interrupt);

        timer.acknowledge_interrupt(CoreId(0)).unwrap();
        assert!(!timer.cores[0].pending_interrupt);
    }

    #[test]
    fn uninit_core_rejects_deadline() {
        let mut timer = TimerImpl::new();
        assert_eq!(
            timer.set_deadline(CoreId(0), TimerTick(1)),
            Err(KernelError::InvalidArgument)
        );
    }

    #[test]
    fn invalid_core_rejected() {
        let mut timer = TimerImpl::new();
        assert_eq!(
            timer.init(CoreId(MAX_CORES as u32)),
            Err(KernelError::InvalidArgument)
        );
    }
}
