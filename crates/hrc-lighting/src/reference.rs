//! Layer 1: CPU references, with no GPU. Slow on purpose: they are what the
//! fast versions are checked against.
//!
//! - [`brute`]: ground truth, many rays per cell.
//! - [`hrc`]: the paper's algorithm, with every intermediate value exposed.
//! - [`sun`]: direct sunlight, and a whole frame with the sun.

pub mod brute;
pub mod hrc;
pub mod sun;
