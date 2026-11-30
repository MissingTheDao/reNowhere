//! Animation scratch: the original passes stack locals by address; the generated code uses this fixed block instead.
/// Scratch block for the original's stack locals that are passed by address (harness maps it; 0x40 bytes).
pub const SCRATCH: u32 = 0x7fff_0000;
