//! x87 extended precision for the generated functions c2rs translates with --x87-ext (finding 19).
//! CW: the program's control word (53-bit precision, round to nearest, every exception masked; measured at run time).
//! The C runtime's math helpers acos and pow run as translated from the player's own exe by a2m's x87gen.py
//! (x87gen.rs: written by tools/gen_game.py for the player's edition, part of the generated set): arguments on the x87
//! stack, the result in ST0 at 80 bits. Their runtime data (the fast-path flag, errno) is the game's memory.
use a2m_x87::machine::Env;
use a2m_x87::{Cw, X80};
use sim::mem::Mem;

#[allow(clippy::all, dead_code)]
#[path = "x87gen.rs"]
mod x87gen;

pub const CW: Cw = Cw(0x027f);

/// The helpers' runtime data: dwords of the game's memory (only the rows the helper table declares reach it).
struct MemEnv<'a>(&'a mut Mem);
impl Env for MemEnv<'_> {
    fn read32(&mut self, addr: u32) -> u32 { self.0.u32(addr) }
    fn write32(&mut self, addr: u32, v: u32) { self.0.set_u32(addr, v) }
}

/// CRT acos (ST0 argument, result in ST0)
pub fn acos(mem: &mut Mem, x: X80) -> X80 { x87gen::acos_run(CW, &mut MemEnv(mem), [x]).st(0) }
/// CRT pow (ST1 base, ST0 exponent; result in ST0)
pub fn pow(mem: &mut Mem, base: X80, exp: X80) -> X80 { x87gen::pow_run(CW, &mut MemEnv(mem), [base, exp]).st(0) }
