//! A text on the screen: a hint, or what somebody says.
use super::super::object::{view, Object};
use super::super::World;
use super::go;

view! {
    /// What a text keeps in its thing.
    Text {
        /// steps it is shown; 0 or less = until something else ends it
        time, set_time: i16 at 0x17c;
        number, set_number: u16 at 0x17e;
        /// where it goes on when it did not fit, 0 = nowhere
        rest, set_rest: u32 at 0x180;
    }
}

impl Text {
    /// In `number`: it was made in this step and is shown from the next one on.
    pub const IS_NEW: u16 = 0x8000;
}

pub fn step(w: &mut World, o: Object) {
    let text = Text(o.0);
    let (timer, time, number) = (o.timer(w.m), text.time(w.m), text.number(w.m));
    if time > 0 && timer == time as u16 {
        if text.rest(w.m) == 0 {
            go(w.m, o);
        } else {
            crate::gen::f_0044e310(w.m, w.sim, w.out, 0, 0, o.0 as i32);
        }
    } else if number & Text::IS_NEW != 0 {
        text.set_number(w.m, number & !Text::IS_NEW);
    } else {
        // The letters are set anew in every step. That starts the timer again, but it has to go on.
        let letters = letters(w, number);
        crate::gen::f_0044d100(w.m, w.sim, w.out, o.0 as i32, letters, super::playing(o).0 as i32);
        o.set_timer(w.m, timer);
    }
}

/// The level's texts: a list of distances from its own beginning, then the letters.
fn letters(w: &World, number: u16) -> u32 {
    const TEXTS: u32 = 0x4b_3a04;
    let texts = w.m.u32(TEXTS);
    texts.wrapping_add(w.m.u16(texts.wrapping_add(2 * number as u32)) as u32)
}

#[cfg(test)]
mod tests {
    use super::super::super::script::tests::Nothing;
    use super::*;
    use crate::mem::Mem;
    use crate::Sim;

    #[test]
    fn new_first_and_gone_at_its_time() {
        let o = Object(0x10_0000);
        let mut m = Mem::default();
        m.add(o.0, vec![0; 0x1000]);
        let step = |m: &mut Mem| super::step(&mut World { m, sim: &Sim {}, out: &mut Nothing::default() }, o);
        Text(o.0).set_time(&mut m, 40);
        Text(o.0).set_number(&mut m, 0x8003);
        step(&mut m);
        assert_eq!((Text(o.0).number(&m), o.state(&m)), (3, 0));
        o.set_timer(&mut m, 40);
        step(&mut m);
        assert_eq!(o.state(&m), super::super::GOES);
    }
}
