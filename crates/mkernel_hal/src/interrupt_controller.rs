use mkernel_domain::error::KernelError;
use mkernel_domain::hal_types::InterruptVector;
use mkernel_services::hal::InterruptController;

/// Maximum number of interrupt vectors supported.
const MAX_VECTORS: usize = 256;

/// Per-vector state.
#[derive(Debug, Clone, Copy)]
struct VectorState {
    enabled: bool,
    priority: u8,
    pending: bool,
}

impl VectorState {
    const fn new() -> Self {
        Self {
            enabled: false,
            priority: 255, // lowest priority by default
            pending: false,
        }
    }
}

/// Simulated interrupt controller for development and testing.
///
/// In a real kernel, this would program an APIC (x86) or GIC (ARM).
/// Here we maintain per-vector enabled/priority/pending state in memory.
pub struct InterruptControllerImpl {
    vectors: [VectorState; MAX_VECTORS],
}

impl InterruptControllerImpl {
    /// Create a new interrupt controller with all vectors disabled.
    pub const fn new() -> Self {
        Self {
            vectors: [VectorState::new(); MAX_VECTORS],
        }
    }

    fn vec_idx(vector: InterruptVector) -> usize {
        vector.0 as usize
    }

    /// Simulate raising an interrupt on a vector (for testing).
    pub fn raise_interrupt(&mut self, vector: InterruptVector) {
        let idx = Self::vec_idx(vector);
        if idx < MAX_VECTORS && self.vectors[idx].enabled {
            self.vectors[idx].pending = true;
        }
    }

    /// Check whether an interrupt is pending on a vector (for testing).
    pub fn is_pending(&self, vector: InterruptVector) -> bool {
        let idx = Self::vec_idx(vector);
        idx < MAX_VECTORS && self.vectors[idx].pending
    }
}

impl InterruptController for InterruptControllerImpl {
    fn enable_interrupt(&mut self, vector: InterruptVector) -> Result<(), KernelError> {
        let idx = Self::vec_idx(vector);
        if idx >= MAX_VECTORS {
            return Err(KernelError::InvalidArgument);
        }
        self.vectors[idx].enabled = true;
        Ok(())
    }

    fn disable_interrupt(&mut self, vector: InterruptVector) -> Result<(), KernelError> {
        let idx = Self::vec_idx(vector);
        if idx >= MAX_VECTORS {
            return Err(KernelError::InvalidArgument);
        }
        self.vectors[idx].enabled = false;
        Ok(())
    }

    fn acknowledge(&mut self, vector: InterruptVector) -> Result<(), KernelError> {
        let idx = Self::vec_idx(vector);
        if idx >= MAX_VECTORS {
            return Err(KernelError::InvalidArgument);
        }
        self.vectors[idx].pending = false;
        Ok(())
    }

    fn set_priority(
        &mut self,
        vector: InterruptVector,
        priority: u8,
    ) -> Result<(), KernelError> {
        let idx = Self::vec_idx(vector);
        if idx >= MAX_VECTORS {
            return Err(KernelError::InvalidArgument);
        }
        self.vectors[idx].priority = priority;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enable_and_raise() {
        let mut ic = InterruptControllerImpl::new();
        let vec = InterruptVector(32);

        ic.enable_interrupt(vec).unwrap();
        ic.raise_interrupt(vec);
        assert!(ic.is_pending(vec));

        ic.acknowledge(vec).unwrap();
        assert!(!ic.is_pending(vec));
    }

    #[test]
    fn disabled_vector_ignores_raise() {
        let mut ic = InterruptControllerImpl::new();
        let vec = InterruptVector(32);

        // Not enabled, so raise should be ignored.
        ic.raise_interrupt(vec);
        assert!(!ic.is_pending(vec));
    }

    #[test]
    fn set_priority() {
        let mut ic = InterruptControllerImpl::new();
        let vec = InterruptVector(10);
        ic.set_priority(vec, 5).unwrap();
        assert_eq!(ic.vectors[10].priority, 5);
    }

    #[test]
    fn disable_clears_enabled() {
        let mut ic = InterruptControllerImpl::new();
        let vec = InterruptVector(10);
        ic.enable_interrupt(vec).unwrap();
        assert!(ic.vectors[10].enabled);
        ic.disable_interrupt(vec).unwrap();
        assert!(!ic.vectors[10].enabled);
    }
}
