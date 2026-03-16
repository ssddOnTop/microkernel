/// Unified error type for all kernel operations.
///
/// Every trait method across the microkernel returns `Result<T, KernelError>`
/// to maintain a consistent error surface without introducing cross-trait
/// dependencies through error types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelError {
    /// The specified thread identifier does not refer to a valid thread.
    InvalidThread,
    /// The specified capability identifier is invalid or has been revoked.
    InvalidCapability,
    /// The specified IPC endpoint does not exist.
    InvalidEndpoint,
    /// The specified resource domain does not exist.
    InvalidDomain,
    /// The caller does not hold sufficient capability rights for this operation.
    PermissionDenied,
    /// A resource limit has been reached (e.g., max threads in a domain).
    ResourceExhausted,
    /// The provided address is invalid or out of range.
    InvalidAddress,
    /// One or more arguments to the operation are invalid.
    InvalidArgument,
    /// The operation would block and non-blocking semantics were requested.
    WouldBlock,
    /// The requested object was not found.
    NotFound,
    /// The resource domain has exhausted its CPU budget for the current period.
    BudgetExceeded,
}
