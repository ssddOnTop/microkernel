/// Static kernel stack allocator.
///
/// Pre-allocates a pool of fixed-size kernel stacks for threads.
/// Each thread gets one 16 KiB stack from this pool.

/// Number of kernel stacks available.
const MAX_STACKS: usize = 32;
/// Size of each kernel stack in bytes (16 KiB).
const STACK_SIZE: usize = 16 * 1024;

/// Storage for all kernel stacks. Placed in BSS.
#[repr(C, align(4096))]
struct StackPool {
    data: [[u8; STACK_SIZE]; MAX_STACKS],
}

impl StackPool {
    const fn new() -> Self {
        Self {
            data: [[0; STACK_SIZE]; MAX_STACKS],
        }
    }
}

static mut STACK_POOL: StackPool = StackPool::new();
/// Bitmap: 1 = allocated, 0 = free.
static mut STACK_BITMAP: u32 = 0;

#[allow(dead_code)]
/// Allocate a kernel stack. Returns the stack top (high address).
///
/// # Safety
/// Must be called with interrupts disabled or from a single context.
pub unsafe fn allocate_stack() -> Option<*mut u8> {
    let bitmap = &mut *(&raw mut STACK_BITMAP);
    let pool = &mut *(&raw mut STACK_POOL);

    if *bitmap == u32::MAX || MAX_STACKS > 32 {
        return None;
    }

    let bit = (!*bitmap).trailing_zeros() as usize;
    if bit >= MAX_STACKS {
        return None;
    }

    *bitmap |= 1u32 << bit;
    // Return the TOP of the stack (high address)
    let base = pool.data[bit].as_mut_ptr();
    Some(base.add(STACK_SIZE))
}

/// Free a previously allocated kernel stack.
///
/// # Safety
/// The pointer must have been returned by `allocate_stack`.
#[allow(dead_code)]
pub unsafe fn deallocate_stack(stack_top: *mut u8) {
    let bitmap = &mut *(&raw mut STACK_BITMAP);
    let pool = &mut *(&raw mut STACK_POOL);

    let base = stack_top.sub(STACK_SIZE);
    let pool_base = pool.data[0].as_ptr() as usize;
    let offset = base as usize - pool_base;
    let idx = offset / STACK_SIZE;

    if idx < MAX_STACKS {
        *bitmap &= !(1u32 << idx);
    }
}
