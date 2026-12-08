//! FLYBY2 screensaver, ported to Rust from the original C sources by
//! Soji Yamakawa (CaptainYS).  See `README.md` for what is ported and how
//! closely.

// The port mirrors the C sources expression for expression.  The original's
// approximate constants (YSPI = 3.14159265, 1.41421356), its index loops and
// its NaN-sensitive negated comparisons are kept on purpose.
#![allow(
    clippy::approx_constant,
    clippy::needless_range_loop,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::manual_range_contains,
    clippy::too_many_arguments
)]

pub mod assets;
pub mod audio;
pub mod aurora;
pub mod engine;
pub mod flyby;
pub mod gpu;
pub mod impulse;
pub mod par;
pub mod present;
pub mod rng;
pub mod sim;
pub mod ui;
pub mod vfs;

#[cfg(target_arch = "wasm32")]
mod web;
