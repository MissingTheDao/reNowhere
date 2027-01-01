//! Starting and stopping the sounds of things. The sound system itself is in `sound`.
use super::main_loop::HALF;
use super::object::Object;
use super::sound::effects::{ask, wish};
use super::World;

/// Starts a sound where `from` is; without a thing it has no place.
pub fn start(w: &mut World, from: Option<Object>, number: i16) {
    call(w, from, number, wish::START);
}

pub fn stop(w: &mut World, from: Object, number: i16) {
    call(w, Some(from), number, wish::STOP);
}

fn call(w: &mut World, from: Option<Object>, number: i16, what: u16) {
    let half = w.m.u8(HALF);
    ask(w.m, from.map_or(0, |o| o.0), number, what, half);
}
