//! Where the PlayStation has its pads, the PC has a packet of the same form, filled from the keyboard. `pads` makes the actions
//! of a step from it. The motors of a pad are missing: the PC's program counts nothing down and moves nothing.
use super::pads::{Pad, LAYOUT};
use super::script::fields::{fixed, game};
use super::{keyboard, World};
use crate::mem::Mem;

/// The first pad's packet and the second's. Nobody ever fills the second one.
const PACKETS: [u32; 2] = [0x4b31c0, 0x4b3200];
const PACKET_SIZE: u32 = 0x22;
/// Where the packets are, for those who fill them.
const PACKET_PLACES: [u32; 2] = [0x4b18d8, 0x4b18dc];

pub mod packet {
    pub use super::super::pads::packet::WITHOUT_STICKS;

    // the byte in the middle
    pub const SELECT: u8 = 0x01;
    pub const START: u8 = 0x08;
    pub const UP: u8 = 0x10;
    pub const RIGHT: u8 = 0x20;
    pub const DOWN: u8 = 0x40;
    pub const LEFT: u8 = 0x80;
    // the byte on the right
    pub const L2: u8 = 0x01;
    pub const R2: u8 = 0x02;
    pub const L1: u8 = 0x04;
    pub const R1: u8 = 0x08;
    pub const TRIANGLE: u8 = 0x10;
    pub const CIRCLE: u8 = 0x20;
    pub const CROSS: u8 = 0x40;
    pub const SQUARE: u8 = 0x80;
}

/// A packet: 0, its kind, two bytes with buttons (a cleared bit is held), and four with how far the sticks are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Packet(u32);

impl Packet {
    /// The first pad's. None before the program has told where it is.
    pub fn of(m: &Mem) -> Option<Packet> {
        Some(Packet(m.u32(PACKET_PLACES[0]))).filter(|packet| packet.0 != 0)
    }

    pub fn set_kind(self, m: &mut Mem, kind: u8) {
        m.set_u8(self.0 + 1, kind);
    }

    /// The buttons that are held, in the middle and on the right.
    pub fn held(self, m: &Mem) -> (u8, u8) {
        (!m.u8(self.0 + 2), !m.u8(self.0 + 3))
    }

    pub fn set_held(self, m: &mut Mem, middle: u8, right: u8) {
        m.set_u8(self.0 + 2, !middle);
        m.set_u8(self.0 + 3, !right);
    }

    fn set_sticks(self, m: &mut Mem, value: u8) {
        for i in 4..8 {
            m.set_u8(self.0 + i, value);
        }
    }
}

pub fn clear_packets(m: &mut Mem) {
    for packet in PACKETS {
        for i in 0..PACKET_SIZE {
            m.set_u8(packet + i, 0);
        }
    }
}

/// Fills the packet of this step: empty at first, then the keyboard is added.
pub fn poll(w: &mut World) {
    const YES: i32 = 1;
    if w.out.pump(w.m) != 0 {
        w.m.set_i32(fixed::RUNNING, 0);
    }
    read_stick(w);
    if w.m.i32(fixed::RUNNING) == YES {
        keyboard::add_to_packet(w);
    } else {
        keyboard::add_to_packet_at_the_end(w);
    }
}

/// Empties the packet and asks for the stick. The program always answers that there is none: its gamepads are added to the packet afterwards. So
/// what the original did with a stick's buttons and directions here is left out.
pub fn read_stick(w: &mut World) {
    const X: u32 = 0x4b1860;
    const Y: u32 = 0x4b1864;
    const BUTTONS: u32 = 0x4b1878;
    const MIDDLE: u8 = 0x80;
    let Some(packet) = Packet::of(w.m) else { return };
    w.m.set_u8(packet.0, 0);
    packet.set_kind(w.m, packet::WITHOUT_STICKS);
    packet.set_held(w.m, 0, 0);
    packet.set_sticks(w.m, MIDDLE);
    let there_is_one = w.out.joy_read(w.m, X, Y, BUTTONS) != 0;
    assert!(!there_is_one, "a stick is not read here any more");
}

/// Places of the motors: whether they were made ready, how long each runs on, how strong, and what goes to the pad.
mod motor {
    pub const READY: u32 = 0x4b3240;
    pub const SMALL_TIME: u32 = 0x4b3241;
    pub const LARGE_TIME: u32 = 0x4b3242;
    pub const STRENGTH: u32 = 0x4b3243;
    pub const SMALL: u32 = 0x4b3244;
    pub const LARGE: u32 = 0x4b3245;
    /// number of the script variable the strength comes from, 0 = none
    pub const STRENGTH_FROM: u32 = 0x4b3246;
}

/// Makes the pads ready, once.
pub fn set_up(w: &mut World) {
    use motor::*;
    // Two numbers nobody looks at come with the motors'.
    for at in [READY, SMALL_TIME, LARGE_TIME, STRENGTH, SMALL, LARGE, STRENGTH_FROM, 0x4b3252, 0x4b36dc] {
        w.m.set_u8(at, 0);
    }
    Pad::of(w.m).clear(w.m);
    set_packets(w.m, PACKETS);
    w.out.input_init(w.m);
}

pub fn set_packets(m: &mut Mem, packets: [u32; 2]) {
    for (place, packet) in PACKET_PLACES.into_iter().zip(packets) {
        m.set_u32(place, packet);
    }
}

/// Nobody can ask the PC's pad for motors, so whatever the scripts of the level want of them is forgotten in every step.
pub fn stop_motors(m: &mut Mem) {
    for at in [motor::SMALL_TIME, motor::LARGE_TIME, motor::SMALL, motor::LARGE, motor::STRENGTH_FROM] {
        m.set_u8(at, 0);
    }
}

/// The player's button layout, one of four, becomes the table `pads` goes by.
pub fn use_layout(m: &mut Mem) {
    const CHOICE: u32 = 0x10051;
    /// For each layout the actions of the buttons, in the order of the table.
    const LAYOUTS: u32 = 0x4ae1f0;
    const FIRST: u32 = 0x1002e;
    const LAYOUT_SIZE: u32 = 2 * LAYOUT.len() as u32;
    /// The directions are always themselves: left, right, up and down. Nobody looks at these.
    const DIRECTIONS: [(u32, u16); 4] = [(0x10026, 0x8000), (0x10028, 0x2000), (0x1002a, 0x1000), (0x1002c, 0x4000)];
    let game = game(m);
    for (at, button) in DIRECTIONS {
        m.set_u16(game + at, button);
    }
    let chosen = LAYOUTS + LAYOUT_SIZE * m.u8(game + CHOICE) as u32;
    m.move_bytes(game + FIRST, chosen, LAYOUT_SIZE);
}

/// How the keys are read: by DirectInput if it has a keyboard, else through Windows. The program answers that there is none, so `keyboard::read`
/// is the only way left.
pub fn choose_key_reader(w: &mut World, by_direct_input: bool) {
    const WANTED: u32 = 0x9ca9c4;
    const KEYBOARD: u32 = 0x4b18c8;
    const BY_DIRECT_INPUT: u32 = 0x402810;
    const BY_WINDOWS: u32 = 0x4028a0;
    w.m.set_u32(WANTED, by_direct_input as u32);
    w.m.set_u32(keyboard::READER, if by_direct_input { BY_DIRECT_INPUT } else { BY_WINDOWS });
    if by_direct_input {
        w.out.input_init(w.m);
        if w.m.u32(KEYBOARD) == 0 {
            w.m.set_u32(keyboard::READER, BY_WINDOWS);
        }
    }
}
