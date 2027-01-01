//! The pose of a model at one picture of an animation. The level's data has a list of short commands for each picture: this part turns so,
//! that one hangs on another now, a new one is added, the box changes. Only what changes from the picture before is said.
use super::animation::Playing;
use super::maths::Turn;
use super::moving::place_of_part;
use super::object::{point, set_point, set_short, set_turn, short, turn, view, Object};
use super::pool;
use crate::mem::Mem;

view! {
    /// One piece of a thing's body.
    Limb {
        next_address, set_next_address: u32 at 0x00;
        /// what is drawn for it, see `kind`
        kind, set_kind: u16 at 0x08;
        /// marks the drawing keeps with its shape
        look, set_look: u32 at 0x0c;
        block_address, set_block_address: u32 at 0x10;
        mesh, set_mesh: u32 at 0x14;
        number, set_number: u32 at 0x18;
    }
}

/// Bits of `Limb::kind`.
pub mod kind {
    pub const FLAT_PICTURE: u16 = 0x1;
    /// shown as the level's data has it, not as one of the skeleton's shapes
    pub const SOLID: u16 = 0x2;
    pub const SHAPE: u16 = 0x4;
    pub const NO_SHAPE: u16 = 0x8;
    pub const TEXTURE_CHANGE: u16 = 0x20;
    pub const HAZE: u16 = 0x40;
    pub const LIGHTS: [u16; 3] = [0x80, 0x100, 0x200];
    /// somebody else moves it: an animation leaves its place alone
    pub const NOT_BY_ANIMATION: u16 = 0x400;
    pub const HIDDEN: u16 = 0x8000;
}

view! {
    /// Where a thing or a part of one stands: a stamp, its placement (at 4), the one in the level, and these.
    Block {
        /// 0 = the placement is to be worked out again
        stamp, set_stamp: u32 at 0x00;
        /// the scale, angles and move it is made of
        shape_address, set_shape_address: u32 at 0x44;
        hangs_on, set_hangs_on: u32 at 0x48;
        /// is emptied together with the others
        last, set_last: u32 at 0x4c;
    }
}

impl Block {
    pub fn of(o: Object) -> Block {
        Block(o.0 + 0x7c)
    }

    pub fn placement_address(self) -> u32 {
        self.0 + 4
    }

    pub fn set_place(self, m: &mut Mem, p: super::maths::Point) {
        set_point(m, self.placement_address() + 0x14, p);
    }
}

impl Limb {
    pub fn all(m: &Mem, o: Object) -> impl Iterator<Item = Limb> + '_ {
        let some = |a: u32| (a != 0).then_some(Limb(a));
        std::iter::successors(some(o.parts_address(m)), move |l| some(l.next_address(m)))
    }

    fn numbered(m: &Mem, o: Object, number: u32) -> Option<Limb> {
        Limb::all(m, o).find(|l| l.number(m) == number)
    }

    pub fn block(self, m: &Mem) -> Block {
        Block(self.block_address(m))
    }

    pub fn show(self, m: &mut Mem) {
        let k = self.kind(m) & !kind::HIDDEN;
        self.set_kind(m, k);
    }
}

/// One command: its length in words and itself, what it changes, what it does, and the part it is for.
#[derive(Clone, Copy)]
struct Command(u32);

impl Command {
    /// Bits 20 to 23.
    const PLACE_ANGLES: u32 = 0x20_0000;
    const PLACE_SCALE: u32 = 0x40_0000;
    const PLACE_MOVE: u32 = 0x80_0000;
    const TAKES_AWAY: u32 = 0x10_0000;

    fn length(self) -> u32 {
        4 * (self.0 >> 24)
    }
    fn has(self, bits: u32) -> bool {
        self.0 & bits != 0
    }
    /// what is to happen with a part, bits 21 to 23
    fn change(self) -> u32 {
        self.0 >> 21 & 7
    }
    fn what(self) -> u32 {
        self.0 >> 16 & 0xf
    }
    fn part(self) -> u32 {
        self.0 & 0xffff
    }
}

/// Runs the commands of the next picture of an animation.
pub fn show(m: &mut Mem, o: Object, p: Playing) {
    let head = p.stream(m);
    let count = m.u32(head) >> 16;
    // The second word of the head is not used.
    let mut at = head + 8;
    let skeleton = p.skeleton(m);
    o.set_grip_part(m, 0);

    // A body that is complete is spoken to by the places of its parts, 1 for the first. While it is being built, it is by their numbers.
    let body: Vec<Limb> = Limb::all(m, o).collect();
    // The part spoken to last: a command without one goes to it.
    let mut last = None;
    for _ in 0..count {
        let c = Command(m.u32(at));
        let part = if body.is_empty() {
            Limb::numbered(m, o, c.part())
        } else {
            // The original does not look whether the body has that many parts.
            c.part().checked_sub(1).and_then(|i| body.get(i as usize).copied())
        };
        if let Some(part) = part {
            last = Some(part);
            part.block(m).set_stamp(m, 0);
        }
        run(m, o, skeleton, c, at + 4, part, last);
        at = at.wrapping_add(c.length());
    }
    p.set_stream(m, at);
}

/// `data` is what stands behind the command. Commands that need `part` do nothing without it, where the original writes to address 8 and ends.
fn run(m: &mut Mem, o: Object, skeleton: u32, c: Command, data: u32, part: Option<Limb>, last: Option<Limb>) {
    match (c.what(), part, last) {
        (0x0, _, Some(l)) => {
            let look = l.look(m) & m.u32(data) | m.u32(data + 4);
            l.set_look(m, look);
        }
        (0x1, Some(l), _) => put(m, l, c, data),
        (0x2, Some(l), _) => {
            let number = m.u16(data) as u32;
            give_shape(m, l, skeleton, number)
        }
        (0x3, _, Some(l)) => {
            let number = m.u32(data);
            hang(m, o, l, number)
        }
        (0x6, _, Some(l)) => {
            // A word behind the shape. The drawing does not read it.
            const BEHIND_SHAPE: u32 = 0x24;
            let (shape, word) = (l.block(m).shape_address(m), m.u32(data));
            m.set_u32(shape + BEHIND_SHAPE, word);
        }
        (0x8, ..) => change_body(m, o, c, part),
        (0x9, ..) => give_box(m, o, data),
        (0xa, _, Some(l)) => grip_with(m, o, l),
        _ => {}
    }
}

/// New angles, scale and move for a part, whichever the command has. Each has its space in the data also when the part does not take it.
fn put(m: &mut Mem, l: Limb, c: Command, mut data: u32) {
    const SHORT_SIZE: u32 = 8;
    l.show(m);
    let takes = l.kind(m) & kind::NOT_BY_ANIMATION == 0;
    let block = l.block(m);
    let shape = block.shape_address(m);
    if c.has(Command::PLACE_ANGLES) {
        if takes {
            let angles = short(m, data);
            set_short(m, shape + 0x10, angles);
        }
        data += SHORT_SIZE;
    }
    if c.has(Command::PLACE_SCALE) {
        if takes {
            let scale = short(m, data).point();
            set_point(m, shape, scale);
        }
        data += SHORT_SIZE;
    }
    if !takes {
        return;
    }
    if c.has(Command::PLACE_ANGLES | Command::PLACE_SCALE) {
        let turn = Turn::z_y_x(short(m, shape + 0x10)).scaled(point(m, shape));
        set_turn(m, block.placement_address(), &turn);
    }
    if c.has(Command::PLACE_MOVE) {
        let to = point(m, data);
        set_point(m, shape + 0x18, to);
        block.set_place(m, to);
    }
}

/// The shape with this number in the skeleton, 1 for the first; 0 = none.
fn give_shape(m: &mut Mem, l: Limb, skeleton: u32, number: u32) {
    const SHAPE_SIZE: u32 = 0x1c;
    if number == 0 {
        l.set_kind(m, kind::NO_SHAPE);
        l.set_mesh(m, 0);
    } else {
        l.set_kind(m, kind::SHAPE);
        l.set_mesh(m, skeleton.wrapping_add((number - 1) * SHAPE_SIZE));
    }
}

/// Hangs a part on the one with this number, or on the thing itself.
fn hang(m: &mut Mem, o: Object, l: Limb, number: u32) {
    let outer = match number {
        0 | 0xffff => Block::of(o).0,
        _ => Limb::numbered(m, o, number).map_or(0, |outer| outer.block_address(m)),
    };
    l.block(m).set_hangs_on(m, outer);
}

/// Adds a part, shows it, hides it or takes it away for good.
fn change_body(m: &mut Mem, o: Object, c: Command, part: Option<Limb>) {
    const SHOW_OR_HIDE: u32 = 5;
    /// bit of `Object::status`
    const HAS_HAZE: u32 = 0x20;
    let add = |m: &mut Mem| Limb(pool::Part::add(m, o, c.part()).0);
    match (c.has(Command::TAKES_AWAY), c.change()) {
        (false, 0) => {
            add(m);
        }
        (false, 1) => {
            add(m).set_kind(m, kind::HAZE);
            let status = o.status(m) | HAS_HAZE;
            o.set_status(m, status);
        }
        (false, n @ 2..=4) => add(m).set_kind(m, kind::LIGHTS[n as usize - 2]),
        (false, SHOW_OR_HIDE) => {
            if let Some(l) = part {
                l.show(m);
            }
        }
        (false, _) => {}
        (true, SHOW_OR_HIDE) => {
            if let Some(l) = part {
                hide(m, l);
            }
        }
        (true, _) => pool::Part::remove(m, o, c.part()),
    }
}

/// Makes a part so small that nothing is left of it.
fn hide(m: &mut Mem, l: Limb) {
    let block = l.block(m);
    let shape = block.shape_address(m);
    set_point(m, shape, Default::default());
    // Five of the nine numbers. A part that is turned keeps the other four, but it is marked as hidden, too.
    let mut t = turn(m, block.placement_address());
    for (row, column) in [(0, 0), (0, 1), (1, 1), (1, 2), (2, 2)] {
        t.0[row][column] = 0;
    }
    set_turn(m, block.placement_address(), &t);
    let k = l.kind(m) | kind::HIDDEN;
    l.set_kind(m, k);
}

/// The thing's box from now on.
fn give_box(m: &mut Mem, o: Object, data: u32) {
    let (low, high, width) = (short(m, data), short(m, data + 6), m.u16(data + 12));
    o.set_box_low(m, low);
    o.set_box_high(m, high);
    o.set_width(m, width);
    let reach = o.margin(m) as i32 + width as i32;
    o.set_reach_square(m, reach.wrapping_mul(reach) as u32);
}

/// This part is the one that holds in this picture.
fn grip_with(m: &mut Mem, o: Object, l: Limb) {
    let block = l.block_address(m);
    let place = place_of_part(m, block);
    o.set_grip(m, place);
    o.set_grip_part(m, block);
}

#[cfg(test)]
mod tests {
    use super::super::maths::{Point, Short};
    use super::*;

    const THING: Object = Object(0x10_0000);
    const PLAYING: Playing = Playing(0x10_0000 + 0x144);
    const STORE: u32 = 0x20_0000;
    const DATA: u32 = 0x30_0000;

    fn memory() -> Mem {
        let mut m = Mem::default();
        m.add(0x4b_0000, vec![0; 0x4000]);
        m.add(THING.0, vec![0; 0x1000]);
        m.add(STORE, vec![0; 0x1000]);
        m.add(DATA, vec![0; 0x1000]);
        m.set_u32(0x4b_2240, STORE);
        m.set_i32(0x4b_2244, 8);
        for i in 0..8 {
            m.set_u32(STORE + 0xb8 * i + 4, 1);
        }
        m
    }

    fn command(length: u32, bits: u32, what: u32, part: u32) -> u32 {
        length << 24 | bits | what << 16 | part
    }

    fn play(m: &mut Mem, count: u32, words: &[u32]) {
        m.set_u32(DATA, count << 16);
        for (i, w) in words.iter().enumerate() {
            m.set_u32(DATA + 8 + 4 * i as u32, *w);
        }
        PLAYING.set_stream(m, DATA);
        show(m, THING, PLAYING);
        assert_eq!(PLAYING.stream(m), DATA + 8 + 4 * words.len() as u32);
    }

    #[test]
    fn a_body_is_built_by_numbers_and_moved_by_places() {
        let mut m = memory();
        PLAYING.set_skeleton(&mut m, 0x5000);
        play(&mut m, 7, &[
            command(1, 0, 8, 10), // add part 10
            command(1, 0, 8, 20),
            command(2, 0, 2, 20), 3, // the third shape
            command(2, 0, 3, 10), 0, // on the thing
            command(2, 0, 3, 20), 10,
            command(4, Command::PLACE_MOVE, 1, 10), 100, 0, 0,
            command(4, Command::PLACE_MOVE, 1, 20), 5, 6, 7,
        ]);
        let limbs: Vec<Limb> = Limb::all(&m, THING).collect();
        assert_eq!(limbs.iter().map(|l| l.number(&m)).collect::<Vec<_>>(), [10, 20]);
        assert_eq!(limbs[1].mesh(&m), 0x5000 + 2 * 0x1c);
        assert_eq!(limbs[1].block(&m).hangs_on(&m), limbs[0].block_address(&m));
        assert_eq!(limbs[0].block(&m).hangs_on(&m), Block::of(THING).0);

        // Now "2" is the second part, whatever its number.
        play(&mut m, 1, &[command(4, Command::PLACE_MOVE, 1, 2), 50, 60, 70]);
        assert_eq!(point(&m, limbs[1].0 + 0x84), Point::new(50, 60, 70));
        assert_eq!(point(&m, limbs[0].0 + 0x84), Point::new(100, 0, 0));
    }

    #[test]
    fn a_part_moved_by_others_skips_its_data() {
        let mut m = memory();
        play(&mut m, 1, &[command(1, 0, 8, 1)]);
        let l = Limb::all(&m, THING).next().unwrap();
        l.set_kind(&mut m, kind::SHAPE | kind::HIDDEN | kind::NOT_BY_ANIMATION);
        let all = Command::PLACE_ANGLES | Command::PLACE_SCALE | Command::PLACE_MOVE;
        let words = [command(8, all, 1, 1), 0x0002_0001, 3, 0x1000_1000, 0x1000, 7, 8, 9];
        play(&mut m, 1, &words);
        assert_eq!(l.kind(&m), kind::SHAPE | kind::NOT_BY_ANIMATION);
        assert_eq!(point(&m, l.0 + 0x84), Point::default());
        l.set_kind(&mut m, kind::SHAPE);
        play(&mut m, 1, &words);
        assert_eq!(short(&m, l.0 + 0x7c), Short::new(1, 2, 3));
        assert_eq!(point(&m, l.0 + 0x6c), Point::new(0x1000, 0x1000, 0x1000));
        assert_eq!(point(&m, l.0 + 0x84), Point::new(7, 8, 9));
    }

    #[test]
    fn a_box_and_its_reach() {
        let mut m = memory();
        THING.set_margin(&mut m, -10);
        play(&mut m, 1, &[command(5, 0, 9, 0), 0x0000_ffff, 0x0004_fffe, 0x0006_0005, 110]);
        assert_eq!((THING.box_low(&m), THING.box_high(&m)), (Short::new(-1, 0, -2), Short::new(4, 5, 6)));
        assert_eq!((THING.width(&m), THING.reach_square(&m)), (110, 10_000));
    }
}
