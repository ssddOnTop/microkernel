/// Simple bitmap-based physical frame allocator.
///
/// Tracks 4KiB frames in a configurable physical memory range.
/// Uses a static bitmap (1 bit per frame). Designed for bare-metal
/// `no_std` use.

use mkernel_domain::memory::PhysicalAddress;

/// Number of 4KiB frames we can track. 4096 frames = 16MiB of memory.
const MAX_FRAMES: usize = 4096;

/// Bitmap storage: each bit represents one 4KiB frame.
/// 4096 bits = 512 bytes = 64 u64s.
const BITMAP_SIZE: usize = MAX_FRAMES / 64;

/// The frame allocator state.
pub struct FrameAllocator {
    /// Bitmap: 1 = used, 0 = free.
    bitmap: [u64; BITMAP_SIZE],
    /// Base physical address of the managed region.
    base: usize,
    /// Total number of frames in this allocator.
    num_frames: usize,
}

#[allow(dead_code)]
impl FrameAllocator {
    pub const fn new() -> Self {
        Self {
            bitmap: [0; BITMAP_SIZE],
            base: 0,
            num_frames: 0,
        }
    }

    /// Initialize the allocator for a given physical range.
    ///
    /// `base` must be 4KiB-aligned. The range covers `[base, base + count * 4096)`.
    pub fn init(&mut self, base: usize, count: usize) {
        self.base = base;
        self.num_frames = if count > MAX_FRAMES { MAX_FRAMES } else { count };
        // Clear bitmap — all frames start as free
        for b in self.bitmap.iter_mut() {
            *b = 0;
        }
    }

    /// Allocate a single 4KiB frame. Returns the physical address.
    pub fn allocate_frame(&mut self) -> Option<PhysicalAddress> {
        for (word_idx, word) in self.bitmap.iter_mut().enumerate() {
            if *word == u64::MAX {
                continue; // all 64 frames in this word are used
            }
            // Find the first zero bit
            let bit = (!*word).trailing_zeros() as usize;
            let frame_idx = word_idx * 64 + bit;
            if frame_idx >= self.num_frames {
                return None;
            }
            // Mark as used
            *word |= 1u64 << bit;
            let addr = self.base + frame_idx * 4096;
            return Some(PhysicalAddress(addr));
        }
        None
    }

    /// Free a previously allocated frame.
    pub fn deallocate_frame(&mut self, addr: PhysicalAddress) {
        let frame_idx = (addr.0 - self.base) / 4096;
        if frame_idx >= self.num_frames {
            return;
        }
        let word_idx = frame_idx / 64;
        let bit = frame_idx % 64;
        self.bitmap[word_idx] &= !(1u64 << bit);
    }

    /// Check if a frame is currently allocated.
    pub fn is_allocated(&self, addr: PhysicalAddress) -> bool {
        let frame_idx = (addr.0 - self.base) / 4096;
        if frame_idx >= self.num_frames {
            return false;
        }
        let word_idx = frame_idx / 64;
        let bit = frame_idx % 64;
        (self.bitmap[word_idx] >> bit) & 1 == 1
    }

    /// Number of free frames remaining.
    pub fn free_count(&self) -> usize {
        let mut count = 0;
        for (word_idx, word) in self.bitmap.iter().enumerate() {
            let remaining = self.num_frames.saturating_sub(word_idx * 64);
            if remaining == 0 {
                break;
            }
            let bits_in_word = if remaining >= 64 { 64 } else { remaining };
            let mask = if bits_in_word == 64 {
                u64::MAX
            } else {
                (1u64 << bits_in_word) - 1
            };
            count += (mask & !word).count_ones() as usize;
        }
        count
    }
}

/// Global frame allocator instance.
pub static mut FRAME_ALLOC: FrameAllocator = FrameAllocator::new();

/// Initialize the global frame allocator.
///
/// # Safety
/// Must be called once during boot.
pub unsafe fn init_frame_allocator(base: usize, count: usize) {
    (*(&raw mut FRAME_ALLOC)).init(base, count);
}
