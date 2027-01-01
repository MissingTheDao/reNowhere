//! MENUSCRIPT=<file> (diagnostic, compiled out of release builds with sim::env_var!): presses made when the game reaches a state, for
//! the menu matrix (a session through title, level and pause is too long for fixed press times). One command a line:
//!   dev pad|key | wait POLLS | until COND | press NAME | now NAME (one poll) | hold NAME POLLS | pressuntil NAME COND | say TEXT | rows | quit
//! COND: title MODE (the title runs in this mode, hex) | paused N | level (a level runs, not the title) | port ROWS|none (pause rows)
//! `pos` prints the player's place, `go X Y Z` puts them there.
//! `vars` prints the pause object's screen and the button tables, `wheel N` turns the mouse wheel by N notches (up positive).
//! `rows` prints the marked row and the game's of the title and the pause menu. Works without PADPLAY; the pad word is replaced.
use crate::renderhost::RenderHost;
use sim::mem::Mem;

struct Script { lines: Vec<String>, at: usize, key: bool, wait: u32, held: u32, name: String, waited: u32 }
thread_local! { static S: std::cell::RefCell<Option<Script>> = const { std::cell::RefCell::new(None) }; }

fn cond(mem: &Mem, c: &str) -> bool {
    let mut w = c.split(' ');
    match (w.next(), w.next()) {
        (Some("title"), Some(m)) => crate::menuhost::on_title_now() && mem.u8(0x4b227b) == u8::from_str_radix(m, 16).expect("mode"),
        (Some("paused"), Some(n)) => mem.u8(0x4b226c) == n.parse::<u8>().expect("paused"),
        (Some("level"), _) => !crate::menuhost::on_title_now() && crate::menuhost::IN_LEVEL.load(std::sync::atomic::Ordering::Relaxed),
        _ => panic!("MENUSCRIPT: condition {c}"),
    }
}
/// (pad bits, keys word, window key) of a press
fn press(name: &str, key: bool) -> (u16, u16, u32) {
    if key { match name { "up" => (0x10, 0, 0), "down" => (0x40, 0, 0), "left" => (0x80, 0, 0), "right" => (0x20, 0, 0), "ok" | "start" => (8, 1, 0), "back" | "pause" => (0, 2, 0x1b),
        "settings" => (0, 0, 0x79), "tab" => (0, 0, 9), _ => panic!("MENUSCRIPT: press {name}") } }
    else { match name { "up" => (0x10, 0, 0), "down" => (0x40, 0, 0), "left" => (0x80, 0, 0), "right" => (0x20, 0, 0), "ok" => (0x4000, 0, 0), "back" => (0x2000, 0, 0),
        "start" => (8, 0, 0), "pause" => (0, 0, 0x1b), "settings" => (1, 0, 0), "tab" => (0x800, 0, 0), _ => panic!("MENUSCRIPT: press {name}") } }
}
thread_local! { static VKS: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) }; }
/// `keys HEX,HEX` (none = let go): real keys, by virtual key, as if held on the keyboard; they go the player's way through r_key_state
pub fn held_keys(k: &mut [u8; 256]) { VKS.with_borrow(|v| for &x in v { k[x as usize] = 0x80; }) }
pub fn poll(h: &mut RenderHost, mem: &mut Mem) {
    let Ok(path) = sim::env_var!("MENUSCRIPT") else { return };
    let mut s = S.take().unwrap_or_else(|| Script { lines: std::fs::read_to_string(path).expect("MENUSCRIPT file").lines().filter(|l| !l.is_empty()).map(String::from).collect(),
        at: 0, key: false, wait: 0, held: 0, name: String::new(), waited: 0 });
    let step = crate::sdlwin::STEP.load(std::sync::atomic::Ordering::Relaxed);
    let (mut bits, mut keys) = (0, 0);
    if s.held > 0 { s.held -= 1; let p = press(&s.name, s.key); (bits, keys) = (p.0, p.1); }
    else if s.wait > 0 { s.wait -= 1; }
    else { loop {
        let Some(l) = s.lines.get(s.at).cloned() else { break };
        let (cmd, arg) = l.split_once(' ').unwrap_or((&l, ""));
        let down = |s: &mut Script, name: &str, h: &mut RenderHost, mem: &mut Mem| { let p = press(name, s.key); s.name = name.into(); s.held = 3; if p.2 != 0 { h.key_down(mem, p.2); } (p.0, p.1) };
        match cmd {
            "dev" => s.key = arg == "key",
            "keys" => { let v = arg.split(',').filter(|x| !x.is_empty()).map(|x| u8::from_str_radix(x, 16).expect("keys")).collect::<Vec<u8>>(); crate::sdlwin::inject_keydowns(&v); VKS.with_borrow_mut(|k| *k = v); }   // held, and typed as a window sends it
            "packet" => eprintln!("[menuscript] step {step} packet {:04x} keys {:#x} actions {:#x}", !mem.u16(0x4b31c2), mem.u16(0x4b18d0), mem.u16(mem.u32(0x52fd00) + 0x1000a)),
            "say" => eprintln!("[menuscript] step {step} {arg}"),
            "rows" => eprintln!("[menuscript] step {step} rows {}", crate::menuhost::rows_now(mem)),
            // the pause object's screen, its selected rows (menus 1, 0x0a, 0x0b, 0x0c), both button tables, the marked line of our pages
            "vars" => { let row = |m: u32| mem.u32(0x4b3e80 + 16 * m + 8); let b = |a: u32, n: u32| (0..n).map(|k| format!("{:02x}", mem.u8(a + k))).collect::<String>();
                eprintln!("[menuscript] step {step} vars {arg} screen {} rows {:?} pads {} keys {} there {:#x} page {:?}", mem.u8(crate::pauseguide::SCREEN_VAR), [1, 0xa, 0xb, 0xc].map(row), b(0x9ca85c, 10), b(0x9ca866, 12), mem.u32(0x9ca858), crate::menuhost::page_now()); }
            // the player's place (object +0xe4 / +0xe8 / +0xec): read, or set (three numbers), for close views at a spot
            "pos" | "go" => { let p = mem.u32(0x4b324c); if p != 0 {
                if cmd == "go" { for (k, v) in arg.split(' ').enumerate().take(3) { mem.set_u32(p + 0xe4 + 4 * k as u32, v.parse::<i32>().expect("go") as u32); } }
                eprintln!("[menuscript] step {step} pos {:?} level {:#x}", [0xe4, 0xe8, 0xec].map(|o| mem.i32(p + o)), mem.u32(mem.u32(0x52fd00) + 0x10000)); } }
            // every thing of the level: number, kind, place, room, the marks that make it asleep, its own distance and the camera's
            "things" => { let (mut o, mut n) = (mem.u32(0x4b3740), 0); let i = |a: u32| mem.i32(a);
                let eye = [0, 4, 8].map(|k| i(0x4b38c0 + k)); eprintln!("[menuscript] step {step} eye {eye:?} rooms {:?}", (0..mem.i16(0x4b39dc).max(0) as u32).map(|k| (mem.i16(0x4b3460 + 20 * k), mem.u8(0x4b3462 + 20 * k))).collect::<Vec<_>>());
                while o != 0 && n < 3000 { let at = [0xe4, 0xe8, 0xec].map(|k| i(o + k)); let far = (0..3).map(|k| ((at[k] - eye[k]) as f64).powi(2)).sum::<f64>().sqrt() as i32;
                    eprintln!("[thing] {o:#x} id {} kind {:#x} at {at:?} room {} rules {:#x} asleep {} own {} far {far} parts {}", mem.u16(o + 0x1c), mem.i16(o + 0x2c), mem.i16(o + 0x26), sim::game::object::Object(o).wake_rules(mem), mem.u32(o + 0x18) >> 8 & 1, mem.u16(o + 0x3e), mem.u32(o + 0x78) != 0);
                    o = mem.u32(o); n += 1; } }
            // `game OFFSET VALUE` (hex): a byte of the game's block, for states that take long to play to (the pause's middle counters: f7, f9)
            "game" => { let (o, v) = arg.split_once(' ').expect("game"); let n = |x: &str| u32::from_str_radix(x, 16).expect("game"); let g = mem.u32(0x52fd00); mem.set_u8(g + n(o), n(v) as u8); }
            // `poke ADDRESS VALUE` (hex): a byte of the game's memory, for states only a level's script makes (a fade over the picture)
            "poke" => { let (a, v) = arg.split_once(' ').expect("poke"); let n = |x: &str| u32::from_str_radix(x, 16).expect("poke"); mem.set_u8(n(a), n(v) as u8); }
            "wheel" => crate::sdlwin::wheel_add(arg.parse().expect("wheel")),
            "wait" => { s.wait = arg.parse().expect("wait"); s.at += 1; break; }
            "now" => { (bits, keys) = down(&mut s, arg, h, mem); s.held = 0; s.at += 1; break; }   // one poll, the next command on the next
            "hold" => { let (name, n) = arg.split_once(' ').expect("hold"); (bits, keys) = down(&mut s, name, h, mem); s.held = n.parse().expect("hold"); s.at += 1; break; }
            "press" => { (bits, keys) = down(&mut s, arg, h, mem); s.wait = 20; s.at += 1; break; }
            "until" | "pressuntil" => {
                let (name, c) = if cmd == "until" { ("", arg) } else { arg.split_once(' ').expect("pressuntil") };
                if cond(mem, c) { s.waited = 0; }
                else {
                    s.waited += 1;
                    if s.waited > 2500 { eprintln!("[menuscript] step {step} STUCK at line {}: {l}", s.at + 1); std::process::exit(3); }
                    if !name.is_empty() && s.waited % 90 == 1 { (bits, keys) = down(&mut s, name, h, mem); }
                    break;
                }
            }
            // the save request a level's script makes (script variable 10 = 6)
            "save" => { mem.set_u8(0x4b226a, 6); s.at += 1; }
            "quit" => { eprintln!("[menuscript] end"); std::process::exit(0); }
            _ => panic!("MENUSCRIPT: {l}"),
        }
        s.at += 1;
    } }
    if !s.key && bits & 0x2000 != 0 && mem.u8(0x4b226c) != 0 { keys |= 2; }   // a real pad's Circle in the pause (renderhost: east_edge)
    if bits | keys != 0 || VKS.with_borrow(|v| v.is_empty()) { mem.set_u16(0x4b31c2, 0xffff & !bits); mem.set_u16(0x4b18d0, keys); }   // held real keys: the game's own packet
    S.set(Some(s));
}
