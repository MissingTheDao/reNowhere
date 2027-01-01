//! What the pause shows besides its texts: how much Bugs has found in the whole game, and how much of what there is in this level.
use super::counters::{distance_at, group, pattern, show, show_energy, show_number, thing, DIGITS};
use super::script::variables::{total, Store};
use super::showing::digits;
use super::World;
use crate::mem::Mem;

/// All golden carrots and all clocks of the game.
const ALL_THERE_IS: u32 = 457;

/// Saved script variables.
mod variable {
    pub const COLLECTED: u16 = 3;
    /// What the third count of a level counts. Few levels have one.
    pub const THIRD: u16 = 4;
    pub const CLOCKS: u16 = 5;
    /// The first two counts of a level: the number of the variable that counts, and how many there are; 0 = this level has none.
    pub const FIRST: u16 = 0xb6;
    pub const FIRST_THERE_ARE: u16 = 0xb7;
    pub const SECOND: u16 = 0xb8;
    pub const SECOND_THERE_ARE: u16 = 0xb9;
    pub const THIRD_THERE_ARE: u16 = 0xba;
}

/// The pictures in the counters' list of patterns.
mod sign {
    pub const CARROT: u32 = 3;
    pub const CLOCK: u32 = 7;
    pub const PERCENT: u32 = 20;
    pub const THIRD: u32 = 24;
    pub const OF: u32 = 25;
}

/// Where each row begins, in the counters' list of things and in that of places.
mod row {
    pub const CARROTS: (u32, u32) = (3, 48);
    pub const CLOCKS: (u32, u32) = (7, 52);
    pub const PERCENT: (u32, u32) = (20, 20);
    pub const FIRST: (u32, u32) = (29, 29);
    pub const SECOND: (u32, u32) = (35, 35);
    pub const THIRD: (u32, u32) = (41, 41);
}

/// Puts everything up when the pause begins. It stays as it is until the counters are hidden at the end.
pub fn show_all(w: &mut World) {
    let get = |m: &Mem, variable| Store::Saved.get(m, variable);
    let collected = get(w.m, variable::COLLECTED);
    show_number(w, group::COLLECTED, collected as u16, true);
    show_energy(w, group::ENERGY, true);

    let (carrots, clocks) = (total(w.m), get(w.m, variable::CLOCKS) as u16);
    show_sum(w, row::CARROTS, sign::CARROT, carrots);
    show_sum(w, row::CLOCKS, sign::CLOCK, clocks);
    show_percent(w, (carrots as u32 + clocks as u32) * 100 / ALL_THERE_IS);

    let first_there_are = get(w.m, variable::FIRST_THERE_ARE);
    if first_there_are != 0 {
        let found = get(w.m, get(w.m, variable::FIRST) as u16);
        show_found(w, row::FIRST, sign::CARROT, found, first_there_are);
    }
    let there_are = get(w.m, variable::SECOND_THERE_ARE);
    if there_are != 0 {
        let found = get(w.m, get(w.m, variable::SECOND) as u16);
        // Without a first count the second one takes its place.
        let places = if first_there_are == 0 { row::FIRST.1 } else { row::SECOND.1 };
        show_found(w, (row::SECOND.0, places), sign::CLOCK, found, there_are);
    }
    let there_are = get(w.m, variable::THIRD_THERE_ARE);
    if there_are != 0 {
        let found = get(w.m, variable::THIRD);
        show_found(w, row::THIRD, sign::THIRD, found, there_are);
    }
}

/// The patterns of a number's last three digits.
fn three_digits(m: &Mem, n: u16) -> [i16; 3] {
    let n = digits(n);
    [n >> 8 & 0xf, n >> 4 & 0xf, n & 0xf].map(|digit| m.i16(DIGITS + 2 * digit))
}

/// A sign and three digits.
fn show_sum(w: &mut World, (things, places): (u32, u32), sign: u32, n: u16) {
    let [hundreds, tens, ones] = three_digits(w.m, n);
    for (i, id) in (0..).zip([pattern(w.m, sign), hundreds, tens, ones]) {
        show_at(w, things + i, places + i, id);
    }
}

/// Up to three digits and the sign behind them. Zeros in front are left out, but not the last digit.
fn show_percent(w: &mut World, percent: u32) {
    /// the pattern of the digit 0
    const ZERO: i16 = 0x1d8;
    let [hundreds, tens, ones] = three_digits(w.m, percent as u16);
    let sign = pattern(w.m, sign::PERCENT);
    let (things, places) = row::PERCENT;
    let left_out = if hundreds != ZERO {
        0
    } else if tens != ZERO {
        1
    } else {
        2
    };
    for (i, id) in (0..).zip([hundreds, tens, ones, sign]).skip(left_out) {
        show_at(w, things + i, places + i, id);
    }
}

/// A sign, "found" and "there are", with two digits each. Of a number above 99 the hundreds are missing.
fn show_found(w: &mut World, (things, places): (u32, u32), sign: u32, found: u8, there_are: u8) {
    /// farther from the eye than the counters of the game, so it looks smaller
    const DISTANCE: i32 = 1500;
    let [_, tens, ones] = three_digits(w.m, found as u16);
    let [_, all_tens, all_ones] = three_digits(w.m, there_are as u16);
    for (i, id) in (0..).zip([pattern(w.m, sign), tens, ones, pattern(w.m, sign::OF), all_tens, all_ones]) {
        show_at(w, things + i, places + i, id);
        let at = distance_at(w.m, thing(w.m, things + i));
        w.m.set_i32(at, DISTANCE);
    }
}

fn show_at(w: &mut World, i: u32, place: u32, id: i16) {
    let o = thing(w.m, i);
    show(w, place, o, id, true);
}
