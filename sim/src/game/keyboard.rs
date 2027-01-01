//! The keys of the keyboard as the buttons of a pad. First the state of all keys is asked for, then the keys the player has chosen are added to
//! the pad's packet.
use super::pad_port::{packet, Packet};
use super::script::fields::fixed;
use super::sound::device::Space;
use super::World;
use crate::mem::Mem;

/// 1 for each key that is down, by the number the keyboard has for it. The numbers above 0x80 are the keys that came later, like the arrows.
const DOWN: u32 = 0x9ca8c0;

mod key {
    pub const ESCAPE: u8 = 0x01;
    pub const TAB: u8 = 0x0f;
    pub const ENTER: u8 = 0x1c;
    pub const SPACE: u8 = 0x39;
    pub const UP: u8 = 0xc8;
    pub const LEFT: u8 = 0xcb;
    pub const RIGHT: u8 = 0xcd;
    pub const DOWN: u8 = 0xd0;
}

fn is_down(m: &Mem, key: u8) -> bool {
    m.u8(DOWN + key as u32) != 0
}

/// Keyboard number and Windows number of each key the game knows, in the order of the keyboard.
const KEYS: [(u8, u8); 89] = [
    // Esc, 1 to 9, 0, backspace, tab
    (0x01, 0x1b), (0x02, b'1'), (0x03, b'2'), (0x04, b'3'), (0x05, b'4'), (0x06, b'5'), (0x07, b'6'), (0x08, b'7'), (0x09, b'8'), (0x0a, b'9'),
    (0x0b, b'0'), (0x0e, 0x08), (0x0f, 0x09),
    (0x10, b'Q'), (0x11, b'W'), (0x12, b'E'), (0x13, b'R'), (0x14, b'T'), (0x15, b'Y'), (0x16, b'U'), (0x17, b'I'), (0x18, b'O'), (0x19, b'P'),
    // Enter, and the left Ctrl
    (0x1c, 0x0d), (0x1d, 0xa2),
    (0x1e, b'A'), (0x1f, b'S'), (0x20, b'D'), (0x21, b'F'), (0x22, b'G'), (0x23, b'H'), (0x24, b'J'), (0x25, b'K'), (0x26, b'L'),
    // the left Shift
    (0x2a, 0xa0),
    (0x2c, b'Z'), (0x2d, b'X'), (0x2e, b'C'), (0x2f, b'V'), (0x30, b'B'), (0x31, b'N'), (0x32, b'M'),
    // the right Shift, * of the number pad, the left Alt, space, caps lock, F1 to F10
    (0x36, 0xa1), (0x37, 0x6a), (0x38, 0xa4), (0x39, 0x20), (0x3a, 0x14),
    (0x3b, 0x70), (0x3c, 0x71), (0x3d, 0x72), (0x3e, 0x73), (0x3f, 0x74), (0x40, 0x75), (0x41, 0x76), (0x42, 0x77), (0x43, 0x78), (0x44, 0x79),
    // the number pad: num lock and scroll lock, 7 8 9 -, 4 5 6 +, 1 2 3, 0 and the point; then F11 and F12
    (0x45, 0x90), (0x46, 0x91), (0x47, 0x67), (0x48, 0x68), (0x49, 0x69), (0x4a, 0x6d), (0x4b, 0x64), (0x4c, 0x65), (0x4d, 0x66), (0x4e, 0x6b),
    (0x4f, 0x61), (0x50, 0x62), (0x51, 0x63), (0x52, 0x60), (0x53, 0x6e), (0x57, 0x7a), (0x58, 0x7b),
    // Windows has one number for both Enter keys. Then the right Ctrl, / of the number pad, print, the right Alt
    (0x9c, 0x0d), (0x9d, 0xa3), (0xb5, 0x6f), (0xb7, 0x2c), (0xb8, 0xa5),
    // home, up, page up, left, right, end, down, page down, insert, delete
    (0xc7, 0x24), (0xc8, 0x26), (0xc9, 0x21), (0xcb, 0x25), (0xcd, 0x27), (0xcf, 0x23), (0xd0, 0x28), (0xd1, 0x22), (0xd2, 0x2d), (0xd3, 0x2e),
];

/// Asks for the state of all keys. The program answers: a recording has none, and the player's settings can put keys in the place of others.
pub fn read(w: &mut World) {
    const FAILED: u32 = 0x45f230;
    /// the highest bit of a key's state
    const IS_DOWN: u32 = 7;
    if w.out.pump(w.m) != 0 {
        w.m.set_i32(fixed::RUNNING, 0);
    }
    let states = Space::new(w.m, 0x120);
    if w.out.key_state(w.m, states.at(0)) == 0 {
        w.out.fmt_log(w.m, FAILED, &[]);
    }
    for (key, of_windows) in KEYS {
        let state = w.m.u8(states.at(of_windows as u32));
        w.m.set_u8(DOWN + key as u32, state >> IS_DOWN);
    }
}

/// Calls the function that reads the keys. There is only one left, see `pad_port::choose_key_reader`.
fn read_through_choice(w: &mut World) {
    crate::kinds::indirect(w.m, w.sim, w.out, READER, &[]);
}
pub const READER: u32 = 0x9ca9c0;

/// The keys the player has chosen, one byte each in this order, and what they are on a pad.
const CHOSEN: u32 = 0x9ca866;
const DIRECTIONS: [u8; 4] = [packet::UP, packet::DOWN, packet::RIGHT, packet::LEFT];
const BUTTONS: [u8; 8] = [packet::L2, packet::R2, packet::L1, packet::R1, packet::TRIANGLE, packet::CIRCLE, packet::CROSS, packet::SQUARE];
const FIRST_BUTTON: u32 = CHOSEN + 4;
/// Behind them the keys for these two; no screen offers them.
const CHOSEN_SELECT: u32 = 0x9ca874;
const CHOSEN_START: u32 = 0x9ca875;

/// Adds the keys that are down to the packet, and notes three that the menus ask for.
pub fn add_to_packet(w: &mut World) {
    const MENU_KEYS: [(u8, u16); 3] = [(key::ENTER, 1), (key::ESCAPE, 2), (key::SPACE, 4)];
    w.m.set_u16(fixed::KEYS, 0);
    read_through_choice(w);
    let m = &mut *w.m;
    let Some(packet) = Packet::of(m) else { return };
    let chosen = |m: &Mem, at| is_down(m, m.u8(at));
    let directions = (CHOSEN..).zip(DIRECTIONS);
    let middle = held(directions.chain([(CHOSEN_SELECT, packet::SELECT), (CHOSEN_START, packet::START)]), |at| chosen(m, at));
    add(m, packet, middle);
    let keys = MENU_KEYS.iter().filter(|(key, _)| is_down(m, *key)).fold(0, |all, (_, bit)| all | bit);
    m.set_u16(fixed::KEYS, keys);
}

/// The same while the program ends: the directions are always the arrows then.
pub fn add_to_packet_at_the_end(w: &mut World) {
    const FIXED: [(u8, u8); 6] = [
        (key::UP, packet::UP),
        (key::RIGHT, packet::RIGHT),
        (key::DOWN, packet::DOWN),
        (key::LEFT, packet::LEFT),
        (key::TAB, packet::SELECT),
        (key::ENTER, packet::START),
    ];
    read_through_choice(w);
    let m = &mut *w.m;
    let Some(packet) = Packet::of(m) else { return };
    let middle = held(FIXED.into_iter(), |key| is_down(m, key));
    add(m, packet, middle);
}

fn held<K>(all: impl Iterator<Item = (K, u8)>, is_down: impl Fn(K) -> bool) -> u8 {
    all.fold(0, |held, (key, bit)| held | if is_down(key) { bit } else { 0 })
}

/// A direction, select or start on the keyboard makes the packet that of a pad without sticks. A round button alone does not.
fn add(m: &mut Mem, packet: Packet, middle: u8) {
    let right = held((FIRST_BUTTON..).zip(BUTTONS), |at| is_down(m, m.u8(at)));
    let (middle_before, right_before) = packet.held(m);
    let middle = middle_before | middle;
    if middle != middle_before {
        packet.set_kind(m, packet::WITHOUT_STICKS);
    }
    packet.set_held(m, middle, right_before | right);
}
