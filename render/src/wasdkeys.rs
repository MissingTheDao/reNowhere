//! WASD keys: the modern layout in the game's own key table (0x9ca866, config.pc offset 0x46: the scancodes of up, down, right, left,
//! L2 camera right, R2 camera left, L1 roll, R1 action, triangle look, circle crouch, cross jump, square kick). The game reads the
//! keys, its Keyboard screen and the key names in its texts from that table, so all of them show and take the keys in use. Only the
//! untouched standard table is replaced: a player who set keys of their own (config.pc) keeps them, in Modern too. The
//! player's own table is kept aside: it is what config.pc gets (menuhost::config_byte), and it comes back when the option is off.
use sim::mem::Mem;
use std::sync::Mutex;

pub const TABLE: u32 = 0x9ca866;
pub type Keys = [u8; 12];
/// W S D A, E and Q camera, Shift roll, F action, R look, Ctrl crouch, Space jump, J kick
pub const WASD: Keys = [0x11, 0x1F, 0x20, 0x1E, 0x12, 0x10, 0x2A, 0x21, 0x13, 0x1D, 0x39, 0x24];

/// the disc's own table: arrows, Q W E R, A S D F
pub const STANDARD: Keys = [0xc8, 0xd0, 0xcd, 0xcb, 0x10, 0x11, 0x12, 0x13, 0x1e, 0x1f, 0x20, 0x21];
/// every key known to the port and used once. The game swaps two actions when a key is taken twice, but does not look at the movement
/// keys, which were no letters: Jump on W would walk and jump
pub fn usable(k: &Keys) -> bool { (0..12).all(|i| !crate::sdlwin::vk_of_dik(k[i]).is_empty() && !k[..i].contains(&k[i])) }

/// the layout in use (settings `wasd_layout`; the player may have changed keys of it on the Keyboard screen)
static LAYOUT: Mutex<Keys> = Mutex::new(WASD);
pub fn set_layout(k: Keys) { *LAYOUT.lock().unwrap_or_else(|e| e.into_inner()) = k; }

/// `own` = the player's table while the layout is in the game's; `put` = what was last put there
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct State { own: Option<Keys>, put: Keys }
#[derive(Clone, Copy, Debug, PartialEq)]
enum Todo { Nothing, Write(Keys), /** the player changed a key: the new layout */ Learn(Keys) }
impl State {
    fn step(&mut self, on: bool, table: Keys, layout: Keys) -> Todo {
        match self.own {
            None if on && table == STANDARD => { self.own = Some(table); self.put = layout; Todo::Write(layout) }
            None => Todo::Nothing,
            Some(own) if !on => { self.own = None; Todo::Write(own) }
            // the settings changed, or the game read config.pc again
            Some(own) if layout != self.put || table == own && own != layout => { self.put = layout; Todo::Write(layout) }
            // not a usable key: the one before stays
            Some(_) if table != self.put && !usable(&table) => Todo::Write(self.put),
            Some(_) if table != self.put => { self.put = table; Todo::Learn(table) }
            Some(_) => Todo::Nothing,
        }
    }
}
thread_local! { static STATE: std::cell::Cell<State> = const { std::cell::Cell::new(State { own: None, put: [0; 12] }) }; }

fn read(mem: &Mem) -> Keys { std::array::from_fn(|i| mem.u8(TABLE + i as u32)) }
/// before the game reads its keys: the table follows the option; Some = the player changed a key (to be kept in the settings)
pub fn poll(mem: &mut Mem, on: bool) -> Option<Keys> {
    let mut s = STATE.get();
    let layout = *LAYOUT.lock().unwrap_or_else(|e| e.into_inner());
    let todo = s.step(on, read(mem), layout);
    STATE.set(s);
    match todo {
        Todo::Nothing => None,
        Todo::Write(k) => { for (i, b) in k.iter().enumerate() { mem.set_u8(TABLE + i as u32, *b); } None }
        Todo::Learn(k) => { set_layout(k); Some(k) }
    }
}
/// a byte of the player's own table while the layout is in its place (what is saved)
pub fn own_byte(a: u32) -> Option<u8> { STATE.get().own.and_then(|k| k.get(a.checked_sub(TABLE)? as usize).copied()) }

/// what works beside the table's keys: the arrows move, the left mouse button kicks and the right one is the action, the right Shift
/// and Ctrl as the left ones. Not while the Keyboard screen waits for a key: only the key itself counts there
pub fn extra_keys(k: &mut [u8; 256], table: Keys, mouse: (bool, bool), waiting: bool) {
    if waiting { return; }
    let held = |v: usize, k: &[u8; 256]| k[v] & 0x80 != 0;
    let mut on = [false; 12];
    for (i, vk) in [0x26, 0x28, 0x27, 0x25].into_iter().enumerate() { on[i] = held(vk, k); }
    on[11] |= mouse.0;
    on[7] |= mouse.1;
    for (vk, dik) in [(0xA1, 0x2A), (0xA3, 0x1D)] { if held(vk, k) { for (i, &d) in table.iter().enumerate() { on[i] |= d == dik; } } }
    for (i, &dik) in table.iter().enumerate() { if on[i] { for &vk in crate::sdlwin::vk_of_dik(dik) { k[vk as usize] = 0x80; } } }
}

/// the layout in renowhere.cfg: twelve scancodes in hex
pub fn to_text(k: Keys) -> String { k.map(|b| format!("{b:02x}")).join(",") }
/// None = not twelve keys the port knows, each once
pub fn from_text(s: &str) -> Option<Keys> {
    let v: Vec<u8> = s.split(',').map(|x| u8::from_str_radix(x.trim(), 16)).collect::<Result<_, _>>().ok()?;
    let k: Keys = v.try_into().ok()?;
    usable(&k).then_some(k)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DISC: Keys = STANDARD;
    #[test]
    fn the_players_own_table_comes_back_and_is_what_is_saved() {
        let mut mem = Mem::default(); mem.add(0x9ca000, vec![0u8; 0x1000]);
        for (i, b) in DISC.iter().enumerate() { mem.set_u8(TABLE + i as u32, *b); }
        set_layout(WASD);
        assert_eq!((poll(&mut mem, false), read(&mem), own_byte(TABLE)), (None, DISC, None), "off: untouched");
        assert_eq!((poll(&mut mem, true), read(&mem)), (None, WASD));
        assert_eq!((own_byte(TABLE), own_byte(TABLE + 11), own_byte(TABLE + 12), own_byte(TABLE - 1)), (Some(0xc8), Some(0x21), None, None));
        // the game's Keyboard screen: K for jump; kept, and nothing written over it
        mem.set_u8(TABLE + 10, 0x25);
        let mut mine = WASD; mine[10] = 0x25;
        assert_eq!((poll(&mut mem, true), poll(&mut mem, true), read(&mem)), (Some(mine), None, mine));
        // config.pc read again: the layout goes in once more, it is not taken for a change
        for (i, b) in DISC.iter().enumerate() { mem.set_u8(TABLE + i as u32, *b); }
        assert_eq!((poll(&mut mem, true), read(&mem)), (None, mine));
        // the option off and on in the settings: the layout as new
        set_layout(WASD);
        assert_eq!((poll(&mut mem, true), read(&mem)), (None, WASD));
        assert_eq!((poll(&mut mem, false), read(&mem), own_byte(TABLE)), (None, DISC, None));
        // keys of the player's own from an earlier version: they stay, and a change on the screen is the game's own business
        let mut own = DISC; own[10] = 0x25;
        for (i, b) in own.iter().enumerate() { mem.set_u8(TABLE + i as u32, *b); }
        assert_eq!((poll(&mut mem, true), read(&mem), own_byte(TABLE)), (None, own, None));
    }
    #[test]
    fn a_movement_key_or_an_unknown_one_is_not_taken() {
        let mut s = State::default();
        assert_eq!(s.step(true, STANDARD, WASD), Todo::Write(WASD));
        for bad in [0x11, 0x20, 0x01] { let mut t = WASD; t[10] = bad; assert_eq!(s.step(true, t, WASD), Todo::Write(WASD), "{bad:#x}"); }
        // a key of another action: the game swaps the two
        let mut t = WASD; t[10] = 0x24; t[11] = 0x39;
        assert_eq!(s.step(true, t, WASD), Todo::Learn(t));
    }
    #[test]
    fn arrows_mouse_and_the_right_hand_keys_work_too() {
        let run = |held: &[usize], mouse, waiting| { let mut k = [0u8; 256]; for &h in held { k[h] = 0x80; } extra_keys(&mut k, WASD, mouse, waiting); (0..256).filter(|&v| k[v] != 0).collect::<Vec<_>>() };
        assert_eq!(run(&[0x26], (false, false), false), [0x26, b'W' as usize]);
        assert_eq!(run(&[0x27], (false, false), false), [0x27, b'D' as usize]);
        assert_eq!(run(&[], (true, true), false), [b'F' as usize, b'J' as usize]);
        assert_eq!(run(&[0xA1], (false, false), false), [0x10, 0xA0, 0xA1]);
        assert_eq!(run(&[0x20, b'E' as usize, 0x0D, 0x1B], (false, false), false), [0x0D, 0x1B, 0x20, b'E' as usize], "the table's own keys as they are");
        assert_eq!(run(&[0x26], (true, false), true), [0x26], "waiting for a key: nothing is added");
    }
    #[test]
    fn the_layout_as_text() {
        assert_eq!(from_text(&to_text(WASD)), Some(WASD));
        for bad in ["", "11", "11,1f,20,1e,12,10,2a,21,13,1d,39,11", "11,1f,20,1e,12,10,2a,21,13,1d,39,ff", "zz,1f,20,1e,12,10,2a,21,13,1d,39,24"] { assert_eq!(from_text(bad), None, "{bad}"); }
    }
}
