//! The game's rules in readable code. Every file here is written by hand; `adapt.rs` lets generated code call it.
pub mod adapt;
pub mod animation;
pub mod awake;
pub mod better;
pub mod camera;
pub mod cheats;
pub mod command_line;
pub mod config;
pub mod contact;
pub mod counters;
pub mod entering;
pub mod far_things;
pub mod flat_animation;
pub mod floor;
pub mod hands;
pub mod hurting;
pub mod keyboard;
pub mod keys;
pub mod kinds;
pub mod leaving;
pub mod loader;
pub mod main_loop;
pub mod maths;
pub mod menus;
pub mod moving;
pub mod object;
pub mod pacing;
pub mod pad_port;
pub mod pads;
pub mod pause_menu;
pub mod picture;
pub mod player;
pub mod pool;
pub mod pose;
pub mod projecting;
pub mod saves;
pub mod rumble;
pub mod script;
pub mod sequence;
pub mod showing;
pub mod sizes;
pub mod sound;
pub mod sounds;
pub mod step;
pub mod text;
pub mod textures;
pub mod thing_scripts;
pub mod ways;
pub mod start;
#[cfg(test)]
mod twins;
#[cfg(test)]
mod twins_2;
#[cfg(test)]
mod twins_drawn;
#[cfg(test)]
mod twins_menus;

use crate::mem::Mem;
use crate::phase_b::OutsideB;
use crate::Sim;

/// Says that a place was reached where the readable code cannot do what the original does, because that depends on chance: NAMEDLOG=1
/// (development) prints it with its step, and a comparison ends there.
pub fn named_difference(what: &str) {
    if crate::env_var!("NAMEDLOG").is_ok() {
        eprintln!("[named] {what}, step {}", crate::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed));
    }
}

/// As `named_difference`, where the original goes on with a number nobody has set. For a comparison (development) LEFTOVERS names a file with the
/// numbers the original had, a line "step number" each: then that number is taken here, counted and printed, and the comparison can go on.
pub fn leftover(what: &str) -> Option<i32> {
    let numbers = crate::env_var!("LEFTOVERS").ok()?;
    let step = crate::stephash_port::CURRENT.load(std::sync::atomic::Ordering::Relaxed);
    let numbers = std::fs::read_to_string(numbers).unwrap_or_else(|e| panic!("LEFTOVERS {numbers}: {e}"));
    let number = number_of(&numbers, step)?;
    eprintln!("[handed] {what}, step {step}: {number}");
    Some(number)
}

/// The number that belongs to a step in the lines "step number".
fn number_of(lines: &str, step: u32) -> Option<i32> {
    lines.lines().find_map(|l| l.split_once(' ').filter(|(s, _)| s.parse() == Ok(step))?.1.trim().parse().ok())
}

#[cfg(test)]
mod leftover_tests {
    use super::number_of;

    #[test]
    fn a_number_goes_with_its_step() {
        assert_eq!(number_of("", 0), None);
        assert_eq!(number_of("12 -7\n120 5\n", 12), Some(-7));
        assert_eq!(number_of("12 -7\n120 5\n", 120), Some(5));
        assert_eq!(number_of("12 -7\n120 5\n", 1), None);
    }
}

/// The game's memory and what lies outside of it: sound, files, picture.
pub struct World<'a> {
    pub m: &'a mut Mem,
    pub sim: &'a Sim,
    pub out: &'a mut dyn OutsideB,
}
