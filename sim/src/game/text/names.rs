//! The names of keys and buttons in a text, as the player has chosen them.
use super::super::keys::{find_key, name_stick_button};
use super::super::World;
use crate::gen::Frame;
use crate::mem::Mem;

/// Not 0 = a stick is used.
const STICK_IS_USED: u32 = 0x9ca858;
/// The settings' places of the key and the stick's button for each button a text can speak of: square, circle, triangle, cross of the
/// PlayStation's pad, then L1, L2, R1, R2.
static CHOSEN: [Chosen; 8] = [
    Chosen { key: 0x9ca871, stick: 0x9ca85f },
    Chosen { key: 0x9ca86f, stick: 0x9ca85d },
    Chosen { key: 0x9ca86e, stick: 0x9ca85c },
    Chosen { key: 0x9ca870, stick: 0x9ca85e },
    Chosen { key: 0x9ca86c, stick: 0x9ca860 },
    Chosen { key: 0x9ca86b, stick: 0x9ca862 },
    Chosen { key: 0x9ca86d, stick: 0x9ca861 },
    Chosen { key: 0x9ca86a, stick: 0x9ca863 },
];

struct Chosen {
    key: u32,
    stick: u32,
}

/// More letters of a name are never shown. In the original they do harm: its room for a name is only that long, and "KEY_LEFTCTRL" with a
/// button of the stick behind it is longer.
const LONGEST: usize = 20;

/// Which code asks for a name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Asked {
    StickButton = 0,
    KeyAndStickButton = 1,
    Key = 2,
}

/// The name for a button. None: there is no button with this number.
pub fn of_button(m: &mut Mem, asked: Asked, button: u8) -> Option<Vec<u8>> {
    let chosen = CHOSEN.get(button as usize)?;
    let mut name = match asked {
        Asked::StickButton => {
            let number = m.u8(chosen.stick) as i32;
            // The original does not look whether there is a name. The settings have only numbers with one.
            name_stick_button(m, number).map_or(Vec::new(), |at| string(m, at))
        }
        _ => key(m, m.u8(chosen.key) as i32),
    };
    let stick = m.u8(chosen.stick) as i32;
    if asked == Asked::KeyAndStickButton && stick != 0 && m.i32(STICK_IS_USED) != 0 {
        name.extend(b" /  Button ");
        // The code of the key 1 is 2, that of 2 is 3 and so on, so a key's name serves as the number. Behind the ninth button this goes wrong:
        // the tenth is called 0, the eleventh KEY_MINUS.
        name.extend(key(m, stick + 1));
    }
    Some(name)
}

/// The original does not look whether there is a name here either.
fn key(m: &Mem, code: i32) -> Vec<u8> {
    find_key(m, code).map_or(Vec::new(), |key| string(m, key.0))
}

fn string(m: &Mem, at: u32) -> Vec<u8> {
    (at..).map(|a| m.u8(a)).take_while(|&c| c != 0).collect()
}

/// Modern: the name becomes the picture of the pad's button or a key cap, and the host remembers which one the next letter stands for.
/// Original: the name stays, cut to what is shown of it. `at`: the last letter that belongs to the code; `x`: where the name will stand.
pub fn or_picture(w: &mut World, asked: Asked, name: &[u8], at: u32, x: i32) -> Vec<u8> {
    // The host reads and writes the game's memory only. The room is where the original has it in its work space.
    const ROOM: u32 = 0x50;
    const NAME: u32 = 0x30;
    let space = Frame::new(ROOM);
    let place = space.0 + NAME;
    let shown = name.iter().copied().take(LONGEST).chain([0]);
    for (i, c) in (0..).zip(shown) {
        w.m.set_u8(place + i, c);
    }
    w.out.key_name(w.m, asked as i32, place, at, x);
    let mut name = string(w.m, place);
    name.truncate(LONGEST);
    name
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::memory;
    use super::*;

    fn with_keys() -> Mem {
        let mut m = memory();
        m.add(0x45_e000, vec![0; 0x1000]);
        for (i, (code, name)) in (0..).zip([(2, "1"), (3, "2"), (57, "KEY_SPACE"), (-1, "")]) {
            let at = 0x45_e030 + 0x24 * i;
            for (k, c) in (0..).zip(name.bytes()) {
                m.set_u8(at + k, c);
            }
            m.set_i32(at + 0x20, code);
        }
        m
    }

    #[test]
    fn the_sticks_button_stands_behind_the_key() {
        let mut m = with_keys();
        m.set_u8(0x9c_a870, 57);
        m.set_u8(0x9c_a85e, 2);
        let name = |m: &mut Mem, asked| String::from_utf8(of_button(m, asked, 3).unwrap()).unwrap();
        assert_eq!(name(&mut m, Asked::KeyAndStickButton), "KEY_SPACE");
        m.set_i32(STICK_IS_USED, 1);
        assert_eq!(name(&mut m, Asked::KeyAndStickButton), "KEY_SPACE /  Button 2");
        assert_eq!(name(&mut m, Asked::Key), "KEY_SPACE");
        assert_eq!(of_button(&mut m, Asked::Key, 8), None);
    }
}
