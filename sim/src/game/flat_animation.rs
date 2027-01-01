//! Animations of flat pictures: enemies and effects that are drawn as one picture turned to the camera, and textures that change. All their
//! pictures stand on a few sheets; an animation is a list of the pictures to show and for how long.
//!
//! It goes on in steps as the animation of a model does (`animation`), and what can happen at a picture has the same bits. What a bit does is
//! not always the same, see `happen`.
use super::animation::{answer, end, event, face, find_entry, flag, into_the_hand, remove_carried, set_shape, Playing};
use super::contact::holds;
use super::maths::{Point, Short};
use super::moving::{place, place_block};
use super::object::{set_point, shape, short, view, Object};
use super::pool;
use super::pose::{kind, Block, Limb};
use super::script::{self, Script};
use super::sounds;
use super::World;
use crate::mem::Mem;

/// The number of the entry that has the sheet.
pub(super) const SHEET: u32 = 8;

/// Bits of `Object::traits`.
const SHOWS_THE_CAMERA_ITS_FACE: u32 = 0x20_0000;
const CHANGES_A_TEXTURE: u32 = 0x20;
/// Bit of `Object::traits_2`: its place in the level is its middle, not its feet.
pub const PLACED_BY_MIDDLE: u32 = 0x400_0000;

view! {
    /// What only flat pictures use of `Playing`.
    OfSheet {
        sheet, set_sheet: u32 at 0x28;
        /// for a texture that changes: its number, a row, and the place of its colours
        texture, set_texture: u16 at 0x2c;
        row, set_row: u16 at 0x2e;
        colours_x, set_colours_x: u16 at 0x30;
        colours_y, set_colours_y: u16 at 0x32;
    }
}

view! {
    /// The list of all pictures of a thing.
    Sheet {
        first, set_first: u32 at 0x10;
        count, set_count: u16 at 0x14;
    }
}

view! {
    /// One picture: where it lies in which texture, and its size.
    Picture {
        look, set_look: u8 at 0x02;
        /// the PlayStation's page of textures; the PC draws by it, too
        page, set_page: u16 at 0x06;
        left, set_left: u8 at 0x08;
        top, set_top: u8 at 0x09;
        /// the PlayStation's place of the colours; for a texture that changes, the PC's number of the new one
        colours, set_colours: u16 at 0x0a;
        width, set_width: u16 at 0x0c;
        height, set_height: u16 at 0x0e;
    }
}

impl Picture {
    const SIZE: u32 = 0x10;

    fn numbered(m: &Mem, p: Playing, number: u32) -> Picture {
        Picture(p.skeleton(m).wrapping_add(number * Picture::SIZE))
    }

    /// The one the running animation shows now.
    pub fn of_animation(m: &Mem, p: Playing) -> Picture {
        let number = m.u8(p.data(m).wrapping_add(2 * p.picture(m) as u32));
        Picture::numbered(m, p, number as u32)
    }

    /// Without an animation the sheet's pictures are shown one after the other.
    pub fn of_row(m: &Mem, p: Playing) -> Picture {
        Picture::numbered(m, p, p.picture(m) as u32)
    }
}

view! {
    /// The part of a thing that is a flat picture: the texture's places of the four corners.
    Face {
        corner_0, set_corner_0: u16 at 0x10;
        colours, set_colours: u16 at 0x12;
        corner_1, set_corner_1: u16 at 0x18;
        page, set_page: u16 at 0x1a;
        corner_2, set_corner_2: u16 at 0x20;
        corner_3, set_corner_3: u16 at 0x28;
        look, set_look: u32 at 0x2c;
    }
}

/// Gives the thing's part this picture.
pub fn show(m: &mut Mem, o: Object, p: Playing, picture: Picture) {
    const SEE_THROUGH: u8 = 8;
    if o.traits(m) & CHANGES_A_TEXTURE != 0 {
        return change_texture(m, o, p, picture);
    }
    let face = Face(o.parts_address(m));
    let (left, top) = (picture.left(m), picture.top(m));
    // The last column and row, cut to a byte each.
    let right = left.wrapping_add(picture.width(m) as u8).wrapping_sub(1);
    let bottom = top.wrapping_add(picture.height(m) as u8).wrapping_sub(1);
    let corner = |x: u8, y: u8| u16::from_le_bytes([x, y]);
    let (page, colours, look) = (picture.page(m), picture.colours(m), picture.look(m) & SEE_THROUGH);
    face.set_page(m, page);
    face.set_colours(m, colours);
    face.set_corner_0(m, corner(left, top));
    face.set_corner_1(m, corner(right, top));
    face.set_corner_2(m, corner(left, bottom));
    face.set_corner_3(m, corner(right, bottom));
    face.set_look(m, look as u32);
}

view! {
    /// The part of a thing that changes a texture: what the PlayStation copied in its picture memory, from where to where.
    Copying {
        from_x, set_from_x: u16 at 0x0c;
        from_y, set_from_y: u16 at 0x0e;
        colours_from_x, set_colours_from_x: u16 at 0x10;
        colours_from_y, set_colours_from_y: u16 at 0x12;
        to_x, set_to_x: u16 at 0x14;
        to_y, set_to_y: u16 at 0x16;
        colours_to_x, set_colours_to_x: u16 at 0x18;
        colours_to_y, set_colours_to_y: u16 at 0x1a;
        width, set_width: u16 at 0x1c;
        height, set_height: u16 at 0x1e;
        colour_count, set_colour_count: u16 at 0x20;
        colour_rows, set_colour_rows: u16 at 0x22;
    }
}

/// Puts a picture in the place of a texture of the level, for water and lights. The PC only notes in its list of textures which one is shown
/// for it; the PlayStation's copy is worked out all the same.
pub fn change_texture(m: &mut Mem, o: Object, p: Playing, picture: Picture) {
    /// for each number of a texture the one that is shown
    const SHOWN_FOR: u32 = 0x4e_5e80;
    let c = Copying(o.parts_address(m));
    let to = OfSheet(p.0);
    let page = picture.page(m) as u32;
    // The picture memory counts in words: 4, 2 or 1 points lie in one, as there are 16, 256 or free colours. The fourth kind does not
    // exist; the original would shift by 31 for it.
    let shift = 2u32.wrapping_sub(page >> 7 & 3);
    let words = |points: u32| points.wrapping_shr(shift) as u16;
    let (left, top) = (picture.left(m) as u32, picture.top(m) as u16);
    let (width, height, shown) = (picture.width(m) as u32, picture.height(m), picture.colours(m));
    let (texture, row, colours_x, colours_y) = (to.texture(m), to.row(m), to.colours_x(m), to.colours_y(m));

    c.set_from_x(m, words(left).wrapping_add((page & 0xf) as u16 * 0x40));
    c.set_from_y(m, top + (page & 0x10) as u16 * 0x10);
    c.set_to_x(m, texture);
    c.set_to_y(m, row);
    c.set_width(m, words(width));
    c.set_height(m, height);
    c.set_colours_from_x(m, (shown & 0x3f) << 4);
    c.set_colours_from_y(m, shown);
    m.set_u32(SHOWN_FOR.wrapping_add((texture as i16 as u32).wrapping_mul(4)), shown as u32);
    c.set_colours_to_x(m, colours_x);
    c.set_colours_to_y(m, colours_y);
    let (count, rows) = match shift {
        2 => (0x10, 1),
        1 => (0x100, 1),
        _ => (0, 0),
    };
    c.set_colour_count(m, count);
    c.set_colour_rows(m, rows);
}

/// Prepares a thing whose sheet is shown picture by picture, from the first one on.
pub fn begin_row(m: &mut Mem, o: Object, p: Playing) {
    let entry = find_entry(m, o, SHEET).expect("a flat picture without a sheet");
    let sheet = Sheet(m.u32(entry + 0x54));
    let (first, last) = (sheet.first(m), sheet.count(m).wrapping_sub(1));
    OfSheet(p.0).set_sheet(m, sheet.0);
    p.set_skeleton(m, first);
    p.set_stream(m, first);
    p.set_last(m, last);
}

/// When the time of a picture is over: on to the next one of the sheet, after the last to the first. Tells whether there is a new one.
pub fn next_in_row(m: &mut Mem, p: Playing) -> bool {
    if p.ticks(m) != 0 {
        return false;
    }
    let (next, pace) = (p.picture(m).wrapping_add(1), p.pace(m));
    p.set_ticks(m, pace);
    p.set_picture(m, if next > p.last(m) { 0 } else { next });
    true
}

/// Goes one step on with an animation, or begins `id` if `asked` says so. Unlike the animation of a model, one that is held or has ended goes on
/// as long as somebody calls.
pub fn play(w: &mut World, o: Object, p: Playing, id: u32, asked: u32) -> i32 {
    if asked & flag::STOP != 0 {
        p.set_flags(w.m, flag::ENDED);
        return answer::STOPPED;
    }
    if asked & flag::GO_ON != 0 && p.flags(w.m) & flag::HOLD != 0 {
        p.remove_flags(w.m, flag::HOLD);
    } else if asked & flag::HOLD != 0 {
        p.add_flags(w.m, flag::HOLD);
        return answer::RUNS;
    }
    p.remove_flags(w.m, flag::BEGINS | flag::LAST_PICTURE);

    // `SAME_DATA` works only in the very first step. Later the original takes the wish itself for the address of an entry; there is nothing.
    let mut entry = if o.parts_address(w.m) == 0 { build_body(w.m, o, p) } else { 0 };
    if asked & (flag::AGAIN | flag::ONCE | flag::SAME_DATA) != 0 {
        if asked & flag::SAME_DATA == 0 {
            let Some(found) = find_entry(w.m, o, id) else {
                p.set_flags(w.m, flag::ENDED);
                return answer::UNKNOWN;
            };
            entry = found;
        }
        begin(w.m, o, p, id, entry, asked);
    }

    if p.picture(w.m) == p.last(w.m) && p.ticks(w.m) == 0 {
        let flags = p.flags(w.m);
        if flags & flag::ONCE != 0 {
            return end(w.m, p);
        }
        p.add_flags(w.m, flag::BEGINS | if flags & flag::AGAIN != 0 { flag::REPEATED } else { 0 });
        go_to(w.m, p, 0);
    }
    let picture = Picture::of_animation(w.m, p);
    show(w.m, o, p, picture);
    // What belongs to a picture happens in its last step.
    if p.ticks(w.m) == 0 {
        play_sounds(w, o, p);
        events(w, o, p);
    }
    if p.ticks(w.m) == 0 {
        let next = p.picture(w.m).wrapping_add(1);
        go_to(w.m, p, next);
    }
    // A picture that is to stay for no step at all stays for 256.
    let ticks = p.ticks(w.m).wrapping_sub(1);
    p.set_ticks(w.m, ticks);
    if p.picture(w.m) == p.last(w.m) {
        p.add_flags(w.m, flag::LAST_PICTURE);
    }
    answer::RUNS
}

/// The first time a thing is seen: gives it its one part. Tells the entry of the sheet.
fn build_body(m: &mut Mem, o: Object, p: Playing) -> u32 {
    let part = Limb(pool::Part::take(m).expect("no part is left in the store").0);
    o.set_parts_address(m, part.0);
    let entry = find_entry(m, o, SHEET).expect("a flat picture without a sheet");
    let sheet = m.u32(entry + 0x54);
    OfSheet(p.0).set_sheet(m, sheet);
    if o.traits(m) & SHOWS_THE_CAMERA_ITS_FACE == 0 {
        part.set_kind(m, kind::TEXTURE_CHANGE);
        return entry;
    }
    part.set_kind(m, kind::FLAT_PICTURE);
    if o.carried_by_address(m) == 0 {
        o.set_shape_parent(m, 0);
        o.set_shape_address(m, o.0 + shape::OWN);
    }
    // `place` leaves flat pictures out: only here they get a placement.
    place_block(m, Block::of(o).0);
    entry
}

/// Takes over an entry of the model from its first picture.
fn begin(m: &mut Mem, o: Object, p: Playing, id: u32, entry: u32, asked: u32) {
    let first = Sheet(OfSheet(p.0).sheet(m)).first(m);
    if o.traits(m) & SHOWS_THE_CAMERA_ITS_FACE != 0 {
        fit_box(m, o, Picture(first));
    }
    let (sound_count, event_count) = (m.u8(entry + 0x10), m.u8(entry + 0x12));
    let (last, data) = (m.u16(entry + 0x50).wrapping_sub(1), m.u32(entry + 0x54));
    p.set_id(m, id);
    p.set_sounds(m, entry + 0x14);
    p.set_sound_count(m, sound_count);
    p.set_events(m, entry + 0x24);
    p.set_event_count(m, event_count);
    p.set_skeleton(m, first);
    p.set_stream(m, first);
    p.set_skip(m, 0);
    p.set_flags(m, asked | flag::BEGINS | flag::RUNS);
    p.set_last(m, last);
    p.set_data(m, data);
    go_to(m, p, 0);
}

/// Each picture has its own time in the animation's list.
fn go_to(m: &mut Mem, p: Playing, picture: u16) {
    let time = m.u8(p.data(m).wrapping_add(2 * picture as u32 + 1));
    p.set_picture(m, picture);
    p.set_pace(m, time);
    p.set_ticks(m, time);
}

/// A box around the first picture of the sheet, in the size of the thing.
fn fit_box(m: &mut Mem, o: Object, picture: Picture) {
    let (width, height, scale) = (picture.width(m) as i32, picture.height(m) as i32, o.scale(m));
    let half = (width >> 1).wrapping_mul(scale.x);
    let (low, high) = ((half.wrapping_neg() >> 12) as i16, (half >> 12) as i16);
    let top = (height.wrapping_mul(scale.y) >> 12).wrapping_neg() as i16;
    o.set_box_low(m, Short::new(low, 0, low));
    o.set_box_high(m, Short::new(high, top, high));
    if o.traits_2(m) & PLACED_BY_MIDDLE != 0 {
        lower_by_half(m, o, picture);
    }
    // The margin grows with every animation that begins: the original adds to it and never sets it back.
    let twice = ((width << 1).wrapping_mul(scale.x) >> 12) as i16;
    let margin = o.margin(m).wrapping_add(twice);
    o.set_margin(m, margin);
    let reach = twice.wrapping_add(high) as u16;
    o.set_width(m, reach);
    o.set_reach_square(m, reach as u32 * reach as u32);
}

/// From the middle of a picture to its feet. The size of the thing does not count.
pub fn lower_by_half(m: &mut Mem, o: Object, picture: Picture) {
    let mut at = o.at(m);
    at.y = at.y.wrapping_add((picture.height(m) >> 1) as i32);
    o.set_at(m, at);
}

/// Sounds at this picture. Unlike those of a model they are played every time.
fn play_sounds(w: &mut World, o: Object, p: Playing) {
    let mut i = 0;
    while i < p.sound_count(w.m) as u32 {
        let s = p.sounds(w.m) + 4 * i;
        if w.m.u8(s + 1) as u16 == p.picture(w.m) {
            let number = w.m.u8(s);
            sounds::start(w, Some(o), number as i16);
        }
        i += 1;
    }
}

/// What the level's data lets happen at this picture. The original stops at the first event whose condition holds, and also at one for another
/// picture, unless the condition of the one before did not hold: a second event is reached only that way.
fn events(w: &mut World, o: Object, p: Playing) {
    let mut held = true;
    let mut i = 0;
    while i < p.event_count(w.m) as u32 {
        let e = p.events(w.m) + 14 * i;
        i += 1;
        if p.picture(w.m) == w.m.u16(e + 4) && o.grip_part(w.m) != 0 {
            let s = Script(e + 6);
            // One question answers with the key that was pressed: then the event happens, and the next one is still asked.
            let answer = crate::script::cond(w.m, w.out, o.0, s.0) as u16;
            held = answer == 1;
            if answer != 0 {
                script::run(w, o, s);
                let (id, what) = (w.m.i16(e), w.m.u16(e + 2));
                happen(w, o, id, what);
            }
        }
        if held {
            return;
        }
    }
}

/// One event. `id` is the number of a pattern for a new thing, or of what Bugs is to do. The bits are those of a model's animation, but here
/// - new things do not remember that Bugs made them, and do not take over the size of the hand;
/// - throwing with a tilt, letting go and the bits for every picture, a missing hand and the hand's turn are not known;
/// - Bugs is taken only if nothing carries him, keeps his size and is hurt by it;
/// - he does not fall and loses no health when he is left.
fn happen(w: &mut World, o: Object, id: i16, what: u16) {
    let has = |bit: u16| what & bit != 0;
    if has(event::REMOVE_CARRIED) {
        remove_carried(w, o);
        o.set_carries_address(w.m, 0);
    }
    if has(event::INTO_THE_HAND) {
        into_the_hand(w, o, id, has(event::NOT_CARRIED));
    }
    let m = &mut *w.m;
    let (grip, room) = (o.grip(m), o.room(m));
    if has(event::AT_THE_HAND) {
        let angles = o.angles(m);
        if let Some(new) = pool::make(m, id, Some(grip), Some(angles)) {
            new.set_room(m, room);
        }
    }
    if has(event::THROW_ASIDE) {
        let hand = Block(o.grip_part(m));
        let angles = |m: &Mem, b: Block| short(m, b.shape_address(m) + 0x10);
        let by_hand = angles(m, hand);
        if let Some(new) = pool::make(m, id, Some(grip), Some(by_hand)) {
            new.set_room(m, room);
            let by_arm = angles(m, Block(hand.hangs_on(m)));
            let mut turned = new.angles(m);
            turned.y = turned.y.wrapping_add(by_arm.y);
            new.set_angles(m, turned);
            place(m, new);
        }
    }
    with_player(m, o, id as u16, what);
}

/// What an event does with Bugs: takes him along, lets him off or hits him.
fn with_player(m: &mut Mem, o: Object, number: u16, what: u16) {
    /// caught by something, or hurt
    const CAUGHT: u32 = 0x300_0000;
    const HIT: u32 = 0x200_0000;
    let has = |bit: u16| what & bit != 0;
    let player = Object::player(m);
    let grip = o.grip(m);
    let ask = |m: &mut Mem| {
        player.set_asked_step(m, 0);
        player.set_asked(m, number);
    };
    let can_be_caught = |m: &Mem| !player.is(m, CAUGHT) && player.carried_by_address(m) == 0 && holds(m, player, grip.short());
    if has(event::TAKE_PLAYER) && can_be_caught(m) {
        // He keeps his place beside the grip, or goes to it.
        let apart = if has(event::PLAYER_TO_THE_GRIP) { Point::default() } else { player.at(m).minus(grip) };
        let (riding, size, hand) = (player.0 + shape::RIDING, player.scale(m), o.grip_part(m));
        set_shape(m, riding);
        set_point(m, riding, size);
        set_point(m, riding + 0x18, apart);
        player.set_at(m, grip);
        player.set_shape_address(m, riding);
        player.set_shape_parent(m, hand);
        ask(m);
        player.set_state(m, HIT);
        o.set_carries_address(m, player.0);
        player.set_carried_by_address(m, o.0);
        place_block(m, Block::of(player).0);
    }
    if has(event::LEAVE_PLAYER) && player.carried_by_address(m) == o.0 && o.carries_address(m) != 0 {
        face(m, player, o, true);
        player.set_shape_address(m, player.0 + shape::OWN);
        player.set_shape_parent(m, 0);
        player.set_carried_by_address(m, 0);
        o.set_carries_address(m, 0);
        ask(m);
    }
    if has(event::HIT_PLAYER) && can_be_caught(m) {
        face(m, player, o, false);
        ask(m);
        player.set_state(m, HIT);
    }
}

#[cfg(test)]
mod tests {
    use super::super::script::tests::Nothing;
    use super::*;
    use crate::Sim;

    const THING: Object = Object(0x10_0000);
    const PLAYING: Playing = Playing(0x10_0000 + 0x144);
    const STORE: u32 = 0x20_0000;
    const DATA: u32 = 0x30_0000;
    /// entries of the model: the sheet, and an animation of two pictures
    const SHEET_ENTRY: u32 = DATA + 0x100;
    const ENTRY: u32 = DATA + 0x200;

    fn memory() -> Mem {
        let mut m = Mem::default();
        for (at, size) in [(0x4b_0000, 0x4000), (0x4e_5000, 0x2000), (0x52_f000, 0x1000), (THING.0, 0x2000), (STORE, 0x1000), (DATA, 0x1000)] {
            m.add(at, vec![0; size]);
        }
        m.set_u32(0x4b_2240, STORE);
        m.set_i32(0x4b_2244, 4);
        for i in 0..4 {
            m.set_u32(STORE + 0xb8 * i + 4, 1);
        }
        m.set_u32(0x4b_324c, THING.0 + 0x1000);
        // two links of the model
        THING.set_models(&mut m, DATA);
        m.set_u32(DATA, DATA + 0x10);
        m.set_u32(DATA + 8, SHEET_ENTRY);
        m.set_u32(DATA + 0x18, ENTRY);
        m.set_u16(SHEET_ENTRY + 0x4e, SHEET as u16);
        m.set_u32(SHEET_ENTRY + 0x54, DATA + 0x300);
        Sheet(DATA + 0x300).set_first(&mut m, DATA + 0x400);
        for i in 0..3u32 {
            let p = Picture(DATA + 0x400 + 0x10 * i);
            p.set_left(&mut m, 10 * i as u8);
            p.set_top(&mut m, 5);
            p.set_width(&mut m, 32);
            p.set_height(&mut m, 48);
        }
        m.set_u16(ENTRY + 0x4e, 20);
        m.set_u16(ENTRY + 0x50, 2);
        m.set_u32(ENTRY + 0x54, DATA + 0x500);
        // picture 2 and then picture 1, each with a time of 2
        for (i, b) in [2, 2, 1, 2].into_iter().enumerate() {
            m.set_u8(DATA + 0x500 + i as u32, b);
        }
        THING.set_scale(&mut m, Point::new(0x1000, 0x1000, 0x1000));
        THING.set_traits(&mut m, SHOWS_THE_CAMERA_ITS_FACE);
        m
    }

    fn step(m: &mut Mem, asked: u32) -> (i32, u8) {
        let mut out = Nothing::default();
        let answer = play(&mut World { m, sim: &Sim {}, out: &mut out }, THING, PLAYING, 20, asked);
        (answer, m.u8(THING.parts_address(m) + 0x10))
    }

    #[test]
    fn pictures_follow_each_other_and_end() {
        let mut m = memory();
        // The first picture stays one step longer than its time, the last one step shorter.
        let seen: Vec<_> = [flag::ONCE, 0, 0, 0, 0].into_iter().map(|asked| step(&mut m, asked)).collect();
        assert_eq!(seen, [(answer::RUNS, 20), (answer::RUNS, 20), (answer::RUNS, 20), (answer::RUNS, 10), (answer::ENDED, 10)]);
        assert_ne!(PLAYING.flags(&m) & flag::ENDED, 0);
    }

    #[test]
    fn the_margin_grows_with_every_begin() {
        let mut m = memory();
        step(&mut m, flag::ONCE);
        assert_eq!((THING.box_low(&m), THING.box_high(&m)), (Short::new(-16, 0, -16), Short::new(16, -48, 16)));
        assert_eq!((THING.margin(&m), THING.width(&m), THING.reach_square(&m)), (64, 80, 6400));
        step(&mut m, flag::ONCE);
        assert_eq!((THING.margin(&m), THING.width(&m)), (128, 80));
    }

    #[test]
    fn only_a_condition_that_fails_leads_to_the_next_event() {
        const NEVER: u8 = 0xff;
        const COUNT_UP: u8 = 3;
        for (first, second_runs) in [(0, false), (NEVER, true)] {
            let mut m = memory();
            step(&mut m, flag::ONCE);
            THING.set_grip_part(&mut m, STORE); // any will do
            PLAYING.set_event_count(&mut m, 2);
            PLAYING.set_ticks(&mut m, 0);
            PLAYING.set_picture(&mut m, 0);
            for (i, condition) in [first, 0].into_iter().enumerate() {
                let s = ENTRY + 0x24 + 14 * i as u32 + 6;
                m.set_u8(s, condition);
                m.set_u8(s + 3, COUNT_UP);
                m.set_u16(s + 4, 1);
                m.set_u16(s + 6, 100 + i as u16);
            }
            step(&mut m, 0);
            assert_eq!((m.u8(0x4b_2260 + 100) != 0, m.u8(0x4b_2260 + 101) != 0), (!second_runs, second_runs));
        }
    }

    #[test]
    fn a_texture_that_changes() {
        let mut m = memory();
        THING.set_traits(&mut m, CHANGES_A_TEXTURE);
        THING.set_parts_address(&mut m, STORE);
        let picture = Picture(DATA + 0x400);
        picture.set_left(&mut m, 0x41);
        picture.set_page(&mut m, 0x80 | 0x13); // 256 colours, lower row, page 3
        picture.set_colours(&mut m, 77);
        OfSheet(PLAYING.0).set_texture(&mut m, 9);
        show(&mut m, THING, PLAYING, picture);
        let c = Copying(STORE);
        assert_eq!((c.from_x(&m), c.from_y(&m), c.width(&m), c.colour_count(&m)), (0x20 + 3 * 0x40, 0x105, 16, 0x100));
        assert_eq!(m.u32(0x4e_5e80 + 4 * 9), 77);
    }
}
