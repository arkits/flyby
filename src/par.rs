//! Row-parallel helpers for the CPU image stages (supersample downsampling,
//! scaling, post-processing).  With the `threads` feature (native default;
//! the browser's threaded build via `wasm-threads`) rows are spread over a
//! rayon pool; otherwise they run in order.  Every row is computed by the
//! same code from the same inputs, so the output is identical either way.
//!
//! The ported rasteriser itself stays single-threaded: its painter's order
//! is part of what the parity checks verify.

/// Call `f(y, row)` for each `width`-long row of `buf`.
pub fn rows_mut<T: Send>(buf: &mut [T], width: usize, f: impl Fn(usize, &mut [T]) + Sync + Send) {
    if width == 0 {
        return;
    }
    #[cfg(feature = "threads")]
    {
        use rayon::prelude::*;
        // Small frames are not worth the hand-off.
        if buf.len() >= 64 * 1024 {
            buf.par_chunks_mut(width).enumerate().for_each(|(y, row)| f(y, row));
            return;
        }
    }
    for (y, row) in buf.chunks_mut(width).enumerate() {
        f(y, row);
    }
}

/// Number of worker threads in use (1 without threads).
pub fn threads() -> usize {
    #[cfg(feature = "threads")]
    {
        rayon::current_num_threads()
    }
    #[cfg(not(feature = "threads"))]
    {
        1
    }
}
