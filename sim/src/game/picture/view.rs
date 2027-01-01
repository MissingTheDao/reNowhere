//! How the camera sees the level: worked out once for every picture, before anything is placed.
use super::super::maths::{angle_of, Placement, Point, Turn, ONE};
use super::super::object::{point, set_placement, set_point};
use crate::mem::Mem;

/// The view for everything with corners: turned, stretched to the picture, and with y up. Its own place stays 0.
const MODEL_VIEW: u32 = 0x4efae0;
/// The view for flat pictures that stand for a thing: z grows with the distance, y goes down as in the level.
const FLAT_VIEW: u32 = 0x4efb00;
/// What is added to a place in the level so that the eye is at 0.
const TO_EYE: u32 = 0x4efb20;
/// The view for flat pictures together with its place, in one piece.
const PLACED_FLAT_VIEW: u32 = 0x52fce0;
const PLACED_FLAT_VIEW_AT: u32 = PLACED_FLAT_VIEW + 0x14;

/// How much a picture of this size stretches what is made for the flat one, 4096 for one. `screen` sets them.
pub const STRETCH_ACROSS: u32 = 0x4efb54;
pub const STRETCH_DOWN: u32 = 0x4efb56;
/// The same downwards for the flat pictures, whose size has no square dots.
pub const FLAT_STRETCH_DOWN: u32 = 0x4efb5c;

const HALF_TURN: i32 = 0x800;

fn stretch(across: i16, down: i16) -> Turn {
    Turn([[across, 0, 0], [0, down, 0], [0, 0, ONE]])
}

/// The way across the ground, without the part behind the point. A way so long that its square does not fit counts as 0.
fn across(way: Point) -> i32 {
    let square = way.x.wrapping_mul(way.x).wrapping_add(way.z.wrapping_mul(way.z));
    if square < 0 { 0 } else { (square as f64).sqrt() as i32 }
}

/// Points the view from the eye to the place the camera looks at. `eye_and_look`: where the two places lie, one after the other.
///
/// `narrower`: for a wide picture everything is made this much narrower, and the renderer takes it back when it draws. So the original's
/// tests for the edges of the picture let through what a wide one shows. 1 = as it is.
pub fn aim(m: &mut Mem, eye_and_look: u32, narrower: f64) {
    let (eye, look) = (point(m, eye_and_look), point(m, eye_and_look + 0xc));
    let back = eye.minus(look);
    let to_eye = Point::default().minus(eye);
    let level = Turn::NONE.then_y(HALF_TURN - angle_of(back.x, back.z));
    let down = angle_of(back.y, across(back));

    let flat = stretch(ONE, m.i16(FLAT_STRETCH_DOWN)).after(&level.then_x(-down));
    set_point(m, TO_EYE, to_eye);
    set_placement(m, FLAT_VIEW, &Placement { turn: flat, at: Point::default() });
    m.move_bytes(PLACED_FLAT_VIEW, FLAT_VIEW, 0x20);
    set_point(m, PLACED_FLAT_VIEW_AT, flat.point(to_eye));

    let across = (m.i16(STRETCH_ACROSS) as f64 * narrower).round() as i16;
    let model = stretch(across, m.i16(STRETCH_DOWN)).after(&level.then_x(HALF_TURN - down));
    set_placement(m, MODEL_VIEW, &Placement { turn: model, at: Point::default() });
}

#[cfg(test)]
mod tests {
    use super::super::super::object::turn;
    use super::*;

    const PLACES: u32 = 0x10_0000;

    fn aimed(eye: Point, look: Point) -> Mem {
        let mut m = Mem::default();
        for a in [0x4ef000, 0x52f000, PLACES] {
            m.add(a, vec![0; 0x1000]);
        }
        for a in [STRETCH_ACROSS, STRETCH_DOWN, FLAT_STRETCH_DOWN] {
            m.set_i16(a, ONE);
        }
        set_point(&mut m, PLACES, eye);
        set_point(&mut m, PLACES + 0xc, look);
        aim(&mut m, PLACES, 1.0);
        m
    }

    #[test]
    fn what_the_camera_looks_at_lies_straight_ahead() {
        let (eye, look) = (Point::new(100, -50, 20), Point::new(100, -50, 1020));
        let m = aimed(eye, look);
        let seen = |view: u32| turn(&m, view).point(look.plus(point(&m, TO_EYE)));
        assert_eq!(seen(FLAT_VIEW), Point::new(0, 0, 1000));
        assert_eq!(seen(MODEL_VIEW), Point::new(0, 0, -1000));
        // The place of the view turns the eye itself to 0.
        let at = point(&m, PLACED_FLAT_VIEW_AT);
        assert_eq!(turn(&m, PLACED_FLAT_VIEW).point(eye).plus(at), Point::default());
    }

    #[test]
    fn a_wide_picture_makes_only_the_model_view_narrower() {
        let (eye, look) = (Point::default(), Point::new(0, 0, 1000));
        let mut m = aimed(eye, look);
        let (model, flat) = (turn(&m, MODEL_VIEW), turn(&m, FLAT_VIEW));
        aim(&mut m, PLACES, 0.625);
        let aside = Point::new(1000, 0, 0);
        assert_eq!(turn(&m, MODEL_VIEW).point(aside).x, model.point(aside).x * 5 / 8);
        assert_eq!(turn(&m, FLAT_VIEW).point(aside), flat.point(aside));
        assert_eq!(m.i16(STRETCH_ACROSS), ONE);
    }

    #[test]
    fn a_way_too_long_for_its_square_counts_as_none() {
        assert_eq!(across(Point::new(3, 99, -4)), 5);
        assert_eq!(across(Point::new(46_341, 0, 0)), 0);
    }
}
