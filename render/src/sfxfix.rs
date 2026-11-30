//! BBLIT-Remaster sfx.c fix_sfx (parity row 23): a positional loop keyed off out of earshot (0x41edb0 at 0x41f3d4,
//! the original writes state 2: the voice is freed without a Stop, the DirectSound loop plays on at its last volume and
//! its loop entry 0x553200 is never removed). Mode 1 (BBLIT's default, "virtual voice"): the loop is stopped as the
//! engine stops it and the voice sleeps (0x8008); once a tick the stock loop reaches the sleeper at its idle branch
//! (0x41f2e1) and it is started again (0x8001) when it comes within earshot. Mode 2: the engine's own stop 0x8002 only.
//! Mode 0: the original. Draft by the local model (modelqueue: sfx_task.md), on_keyoff / on_idle / pre_tick and the
//! state masks rewritten in review. Voices 0x4b3260 [24 x 0x14]: +0 state, +4 owner, +8 sound definition, +0xc/+0xd
//! volume L/R, +0xe start group; loops 0x553200 [<= 10 x 0x10], count 0x4b1c84.
use sim::mem::Mem;

pub const M_OFF: i32 = 0;
pub const M_VOICE: i32 = 1;
pub const M_STOP: i32 = 2;
const F_USED: u16 = 0x8000;
const F_START: u16 = 0x0001;
const F_STOP: u16 = 0x0002;
const F_SLEEP: u16 = 0x0008;
const SLEEP_MAX: usize = 10;
const SLOT_RESERVE: usize = 3;
const WAKE_VOL: u16 = 8;

/// FIXSFX (0 / 1 / 2), default 1 as BBLIT
pub fn mode() -> i32 {
    static M: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *M.get_or_init(|| std::env::var("FIXSFX").ok().and_then(|v| v.parse().ok()).filter(|v| (0..=2).contains(v)).unwrap_or(1))
}

fn def_sample(m: &Mem, def: u32) -> u32 {
    let k = ((m.u8(def + 2) as u32) << 4) + (m.u8(def + 3) as u32);
    let bank2 = (m.u8(def + 5) & 4) != 0;
    let s = m.u16((if bank2 { 0x54f1e4 } else { 0x54afc4 }) + k * 8);
    if bank2 {
        (s as u32) + m.u16(0x4b1c80) as u32
    } else {
        s as u32
    }
}

fn loop_find(m: &Mem, smp: u32, owner: u32) -> Option<usize> {
    let n = m.u32(0x4b1c84) as usize;
    let max = if n > 10 { 10 } else { n };
    for i in 0..max {
        let entry = 0x553200 + (i * 16) as u32;
        if m.u32(entry) == smp && m.u32(entry + 12) == owner {
            return Some(i);
        }
    }
    None
}

fn loop_stop(m: &mut Mem, k: usize, stop: &mut dyn FnMut(&mut Mem, u32)) {
    let e = 0x553200 + (k * 16) as u32;
    let smp = m.u32(e);
    let pair = m.u32(e + 4);
    let obj = if smp < 0x80 { m.u32(0x54efe0 + (smp * 4)) } else { 0 };
    let n = m.u32(0x4b1c84) as usize;
    if obj != 0 && pair <= 8 {
        let buf1 = m.u32(obj + (pair * 4));
        let buf2 = m.u32(obj + ((pair + 1) * 4));
        if buf1 != 0 {
            stop(m, buf1);
        }
        if buf2 != 0 {
            stop(m, buf2);
        }
    }
    for j in k..(n - 1) {
        let src = 0x553200 + ((j + 1) * 16) as u32;
        let dst = 0x553200 + (j * 16) as u32;
        m.set_u32(dst, m.u32(src));
        m.set_u32(dst + 4, m.u32(src + 4));
        m.set_u32(dst + 8, m.u32(src + 8));
        m.set_u32(dst + 12, m.u32(src + 12));
    }
    m.set_u32(0x4b1c84, (n - 1) as u32);
}

fn sleepers(m: &Mem) -> usize {
    let mut n = 0;
    for k in 0..24 {
        let s = 0x4b3260 + (k * 20) as u32;
        if is_sleeper(m, s) {
            n += 1;
        }
    }
    n
}

fn free_slots(m: &Mem) -> usize {
    let mut n = 0;
    for k in 0..24 {
        let s = 0x4b3260 + (k * 20) as u32;
        if (m.u16(s) & F_USED) == 0 {
            n += 1;
        }
    }
    n
}

fn sleeper_twin(m: &Mem, owner: u32, smp: u32, except: u32) -> u32 {
    for k in 0..24 {
        let s = 0x4b3260 + (k * 20) as u32;
        if s != except && is_sleeper(m, s) && m.u32(s + 4) == owner && m.u32(s + 8) != 0 && def_sample(m, m.u32(s + 8)) == smp {
            return s;
        }
    }
    0
}

fn owner_alive(m: &Mem, owner: u32) -> bool {
    owner != 0 && (m.u32(owner + 4) & 1) == 0
}

fn is_sleeper(m: &Mem, v: u32) -> bool {
    m.u16(v) & (F_USED | 0xff) == F_USED | F_SLEEP
}

fn group_ok(m: &Mem, v: u32) -> bool {
    m.u8(v + 0xe) as u16 == m.u16(0x4b39c0)   // 0x41ef63: movzx dx,[esi+0xe]; cmp dx,[ebp+8]
}

/// 0x41f3d4 (instead of `mov word [esi], 2`; v = the voice, smp = the sample number): the new voice state
pub fn on_keyoff(m: &mut Mem, v: u32, smp: u32, mode: i32, stop: &mut dyn FnMut(&mut Mem, u32)) -> u16 {
    let owner = m.u32(v + 4);
    let k = loop_find(m, smp, owner);
    if mode == M_OFF { return F_STOP; }
    if mode == M_VOICE && owner_alive(m, owner) && group_ok(m, v) {
        let twin = sleeper_twin(m, owner, smp, v);
        if twin != 0 || sleepers(m) < SLEEP_MAX {
            if let Some(k) = k { loop_stop(m, k, stop); }
            return if twin != 0 { 0 } else { F_USED | F_SLEEP };
        }
    }
    F_USED | F_STOP
}

fn wake_vol(m: &mut Mem, owner: u32, def: u32, vol: &mut dyn FnMut(&mut Mem, u32, u32) -> u16) -> bool {
    let lr = vol(m, owner, def);
    (lr & 0xff) >= WAKE_VOL || (lr >> 8) >= WAKE_VOL
}

/// 0x41f2e1 (the voice is in use but neither starting, stopping nor playing): a sleeper wakes within earshot
pub fn on_idle(m: &mut Mem, v: u32, mode: i32, vol: &mut dyn FnMut(&mut Mem, u32, u32) -> u16) {
    if !is_sleeper(m, v) { return; }
    let (owner, def) = (m.u32(v + 4), m.u32(v + 8));
    if mode != M_VOICE || !owner_alive(m, owner) || def == 0 || !group_ok(m, v) {
        m.set_u16(v, 0);
        return;
    }
    if wake_vol(m, owner, def, vol) { m.set_u16(v, F_USED | F_START); }
}

/// 0x41da00 (DirectSound set up again: level load, game start): the voices of the last session are dropped
pub fn on_init(m: &mut Mem, mode: i32) {
    if mode == M_OFF { return; }
    for k in 0..24u32 { m.set_u16(0x4b3260 + 0x14 * k, 0); }
}

/// 0x41edb0 entry, mode 1: a repeated request of a loop that has a sleeping voice is dropped out of earshot or replaces
/// the sleeper within it; then sleepers give way while fewer than SLOT_RESERVE voices are free
pub fn pre_tick(m: &mut Mem, vol: &mut dyn FnMut(&mut Mem, u32, u32) -> u16) {
    for k in 0..24u32 {
        let v = 0x4b3260 + 0x14 * k;
        let (owner, def) = (m.u32(v + 4), m.u32(v + 8));
        if m.u16(v) & (F_USED | 0xff) != F_USED | F_START || def == 0 || m.u8(def + 4) & 0x20 == 0 || !owner_alive(m, owner)
            || !group_ok(m, v) { continue; }
        let twin = sleeper_twin(m, owner, def_sample(m, def), v);
        if twin == 0 { continue; }
        if wake_vol(m, owner, def, vol) { m.set_u16(twin, 0); } else { m.set_u16(v, 0); }
    }
    for k in 0..24u32 {
        if free_slots(m) >= SLOT_RESERVE { break; }
        let v = 0x4b3260 + 0x14 * k;
        if is_sleeper(m, v) { m.set_u16(v, 0); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// one voice (slot 0) playing sample 5 of owner 0x600000, with its loop entry 0
    fn setup() -> Mem {
        let mut m = Mem::default();
        m.add(0x4b1800, vec![0; 0x2800]);
        m.add(0x54a000, vec![0; 0x9400]);   // 0x54afc4 programs .. 0x553240 loops
        m.add(0x600000, vec![0; 0x100]);
        let (v, def, owner) = (0x4b3260u32, 0x600080u32, 0x600000u32);
        m.set_u16(v, 0x8004); m.set_u32(v + 4, owner); m.set_u32(v + 8, def);
        m.set_u16(def + 4, 0x20);           // positional loop, bank 1, program (0, 1)
        m.set_u16(def + 2, 0x0100);         // byte 2 = 0, byte 3 = 1 -> k = 1
        m.set_u16(0x54afc4 + 8, 5);         // program 1 -> sample 5
        m.set_u32(0x54efe0 + 4 * 5, 0x600040);   // sample object: buffers at +0.. (pair 2 -> +8, +0xc)
        m.set_u32(0x600048, 0x1111); m.set_u32(0x60004c, 0x2222);
        m.set_u32(0x553200, 5); m.set_u32(0x553204, 2); m.set_u32(0x55320c, owner);
        m.set_u32(0x4b1c84, 1);
        m
    }
    #[test]
    fn sleep_and_wake() {
        let mut m = setup();
        let mut stopped = vec![];
        let st = on_keyoff(&mut m, 0x4b3260, 5, M_VOICE, &mut |_, b| stopped.push(b));
        assert_eq!(st, 0x8008);
        assert_eq!(stopped, vec![0x1111, 0x2222]);
        assert_eq!(m.u32(0x4b1c84), 0);
        m.set_u16(0x4b3260, st);
        on_idle(&mut m, 0x4b3260, M_VOICE, &mut |_, _, _| 0x0307);   // still out of earshot
        assert_eq!(m.u16(0x4b3260), 0x8008);
        on_idle(&mut m, 0x4b3260, M_VOICE, &mut |_, _, _| 0x0308);
        assert_eq!(m.u16(0x4b3260), 0x8001);
        // a dead owner (ActorFree sets +4 bit 0): the sleeper is dropped
        m.set_u16(0x4b3260, 0x8008); m.set_u32(0x600004, 1);
        on_idle(&mut m, 0x4b3260, M_VOICE, &mut |_, _, _| 0xffff);
        assert_eq!(m.u16(0x4b3260), 0);
        // mode 0 = the original state 2, the loop stays
        let mut m = setup();
        assert_eq!(on_keyoff(&mut m, 0x4b3260, 5, M_OFF, &mut |_, _| panic!()), 2);
        assert_eq!(m.u32(0x4b1c84), 1);
    }
}
