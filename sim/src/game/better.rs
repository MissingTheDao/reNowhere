//! What the settings improve inside the game. Without any setting everything is as in the original (`Better::ORIGINAL`).
//!
//! The host says what is wanted before a step and before a picture (`set`), and the game's code reads it where it decides (`now`).
//! It is no part of the game's memory: a saved or recorded game does not know with which settings it was played.
use crate::mem::Mem;
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Better {
    /// The picture is wider than four to three.
    pub wide: Option<Wide>,
    /// The rooms some doors further on are drawn, too. Only a wide picture asks for it.
    pub far_rooms: bool,
    /// How far one sees, in hundredths of the original.
    pub sight: i32,
    /// The renderer makes the fog for every dot, so the corners get none.
    pub fog_by_dots: bool,
    /// A face with four corners stays whole at the edge of the screen. The original cuts it into two, and its picture bends there.
    pub whole_faces: bool,
    /// A face with four corners is left out only if both its halves are turned away. The original looks at the first.
    pub both_halves: bool,
    /// How far away things take part, in hundredths of the original.
    pub things_from: i32,
    /// The store for the parts of things has more places. Only things that take part from farther away need them.
    pub more_parts: bool,
    /// Steps a jump asked for too early still counts, 0 = as in the original.
    pub jump_waits: i32,
    /// Loops too far away sleep and wake again, no voice of the last level goes on, and the music finds its track after a skipped speech.
    pub sound_fixes: bool,
    /// Every sound comes from its own side, and those that follow a thing go along. The original has left and right the wrong way around for all
    /// but the repeating part of a loop, and sets the side of a loop once.
    pub sides_follow: bool,
    /// Sounds get softer with the distance as on the PlayStation, each for itself, and one that cannot be heard takes no voice.
    pub loud_as_near: bool,
    /// The music plays on while it gets dark and light within a level, and is quiet in the pause.
    pub music_plays_on: bool,
    /// The pause makes the picture darker without a veil of grey.
    pub pause_only_darkens: bool,
    /// Far things without a rule to sleep are left out while their room is not drawn, see `picture::strays`.
    pub no_strays: bool,
}

/// A picture wider than the original's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wide {
    /// the size of the picture that is made, as the host tells it to the renderer
    pub width: u32,
    pub height: u32,
    /// How much narrower everything is while the game looks for what can be seen, 1 = as it is. The renderer makes it as wide again.
    pub narrower: f64,
    /// The counters stand at the edges of the wide picture, not at those of the original's.
    pub counters_at_edges: bool,
}

impl Better {
    pub const ORIGINAL: Better =
        Better {
            wide: None,
            far_rooms: false,
            sight: 100,
            fog_by_dots: false,
            whole_faces: false,
            both_halves: false,
            things_from: 100,
            more_parts: false,
            jump_waits: 0,
            sound_fixes: false,
            sides_follow: false,
            loud_as_near: false,
            music_plays_on: false,
            pause_only_darkens: false,
            no_strays: false,
        };
}

thread_local! { static NOW: Cell<Better> = const { Cell::new(Better::ORIGINAL) }; }

pub fn now() -> Better {
    NOW.get()
}

pub fn set(better: Better) {
    NOW.set(better);
}

impl Wide {
    /// `picture`: the size of the picture that is made; `window`: the size it is shown at, which decides how wide the view is.
    pub fn new(picture: (u32, u32), window: (u32, u32), counters_at_edges: bool) -> Wide {
        /// The view is this much wider than the window, so that nothing appears at its edge while the camera turns.
        const MORE_THAN_SHOWN: f64 = 1.0 + 20.0 / 100.0;
        let of_original = (4.0 / 3.0) / (window.0.max(1) as f64 / window.1.max(1) as f64);
        let narrower = if of_original >= 1.0 { 1.0 } else { of_original / MORE_THAN_SHOWN };
        Wide { width: picture.0, height: picture.1, narrower, counters_at_edges }
    }

    /// Half the width a thing is looked for in, for one that is 256 in the original.
    pub fn half_width_of_view(self) -> i32 {
        const ORIGINAL: i32 = 256;
        const NARROWEST: f64 = 0.3;
        if self.narrower > NARROWEST && self.narrower < 1.0 { (ORIGINAL as f64 / self.narrower).ceil() as i32 } else { ORIGINAL }
    }

    /// The width of a sheet that goes from edge to edge, where the game counts with `width` for the original's picture.
    pub fn from_edge_to_edge(self, width: u32) -> u32 {
        let of_original = (self.height * 4 / 3).min(self.width).max(1);
        (width as u64 * self.width as u64 / of_original as u64).min(0xffff) as u32
    }

    /// The width and height the counters are placed in; `size`: those of the picture the game knows.
    pub fn counters_in(self, m: &Mem, size: (u32, u32)) -> (u32, u32) {
        /// Wider than sixteen to nine they would be too far from the middle to be seen together.
        const WIDEST: u32 = 178;
        if self.counters_at_edges {
            (size.0.min(size.1 * WIDEST / 100), size.1)
        } else {
            (m.u32(0x9ca830) & 0xffff, m.u32(0x9ca834) & 0xffff)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_window_sees_more() {
        let w = Wide::new((683, 384), (1920, 1080), true);
        assert!((w.narrower - 0.625).abs() < 1e-12);
        assert_eq!(w.half_width_of_view(), 410);
        // 384 high are 512 wide in the original.
        assert_eq!(w.from_edge_to_edge(512), 683);
        assert_eq!(w.from_edge_to_edge(256), 341);
    }

    #[test]
    fn a_window_as_the_originals_sees_the_same() {
        let w = Wide::new((512, 384), (1024, 768), true);
        assert_eq!((w.narrower, w.half_width_of_view(), w.from_edge_to_edge(640)), (1.0, 256, 640));
        // Higher than wide: nothing is made wider than it is.
        assert_eq!(Wide::new((512, 384), (600, 800), true).narrower, 1.0);
    }

    #[test]
    fn counters_stay_near_the_middle_of_a_very_wide_picture() {
        let mut m = Mem::default();
        m.add(0x9c_a000, vec![0; 0x1000]);
        m.set_u32(0x9c_a830, 640);
        m.set_u32(0x9c_a834, 480);
        let at_edges = Wide::new((896, 384), (3440, 1440), true);
        assert_eq!(at_edges.counters_in(&m, (896, 384)), (683, 384));
        assert_eq!(at_edges.counters_in(&m, (600, 384)), (600, 384));
        let in_original = Wide { counters_at_edges: false, ..at_edges };
        assert_eq!(in_original.counters_in(&m, (896, 384)), (640, 480));
    }

    #[test]
    fn nothing_is_better_until_somebody_says_so() {
        assert_eq!(now(), Better::ORIGINAL);
    }
}
