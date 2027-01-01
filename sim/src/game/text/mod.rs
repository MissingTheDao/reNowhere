//! Texts: how one is put on the screen, how its letters are set, and how they are drawn. What a text does from then on is in `kinds::text`.
pub mod codes;
pub mod colours;
pub mod drawing;
pub mod layout;
pub mod names;

use super::kinds::playing;
use super::kinds::text::Text;
use super::object::Object;
use super::{pool, World};
pub use layout::lay_out;

/// Puts the text with this number on the screen, as a new thing. The answer is that of `lay_out`; 0 when there is no room for one more.
pub fn put_up(w: &mut World, number: i32) -> u8 {
    let Some(o) = pool::make(w.m, colours::TEXT, None, None) else { return 0 };
    let first = colours::take_sheet(w.m, o);
    playing(o).set_skeleton(w.m, first);
    let text = Text(o.0);
    text.set_rest(w.m, 0);
    text.set_number(w.m, (number as u16).wrapping_add(Text::IS_NEW));
    let letters = letters(w, number, o);
    let room = Object::player(w.m).room(w.m);
    o.set_room(w.m, room);
    if is_menu_open(w) {
        const GOES_ON_IN_PAUSE: u32 = 0x4000_0000;
        let traits = o.traits_2(w.m) | GOES_ON_IN_PAUSE;
        o.set_traits_2(w.m, traits);
    }
    lay_out(w, o, letters)
}

/// The next page of a text, behind the wait of the last one.
pub fn go_on(w: &mut World, o: Object) -> u8 {
    let text = Text(o.0);
    let rest = text.rest(w.m);
    text.set_rest(w.m, 0);
    lay_out(w, o, rest)
}

/// Where the letters of a text are. The port's own menus have texts with numbers the level does not know. Original: in the level's list.
fn letters(w: &mut World, number: i32, o: Object) -> u32 {
    w.out.text_ptr(w.m, number, o.0 as i32) as u32
}

/// The pause's menu or its settings.
fn is_menu_open(w: &World) -> bool {
    const PAUSE: u32 = 0x4b226c;
    const MENU: u8 = 1;
    const SETTINGS: u8 = 3;
    [MENU, SETTINGS].contains(&w.m.u8(PAUSE))
}
