//! Words of the command line for a tool of the artists, which works out the 256 colours of a level. The tool is not in the port, but its words
//! are read at every start.
use super::super::World;

#[derive(Clone, Copy)]
enum Sets {
    Number,
    One,
    /// a hundredth of the number, in 64 bits
    Hundredth,
}

/// A word: where it lies in capitals and in small letters, its length, the value it sets, and how. The number follows it at once.
///
/// They are found anywhere, in other words, too: `/no_skip` contains `/n`, and `/OPENGL` contains `/O`, which sets 0 because no number follows.
const WORDS: [(u32, u32, u32, u32, Sets); 11] = [
    // /Q
    (0x4ac1b4, 0x4ac1b0, 2, 0x4ac0c8, Sets::Number),
    // /SAM
    (0x4ac1a8, 0x4ac1a0, 4, 0x4ac0cc, Sets::Number),
    // /R
    (0x4ac19c, 0x4ac198, 2, 0x4ac0bc, Sets::Number),
    // /O
    (0x4ac194, 0x4ac190, 2, 0x4ac0b8, Sets::Number),
    // /W
    (0x4ac18c, 0x4ac188, 2, 0x4ac0c0, Sets::Number),
    // /N
    (0x4ac184, 0x4ac180, 2, 0x4ac0d0, Sets::One),
    // /SORT
    (0x4ac178, 0x4ac170, 5, 0x4ac0c4, Sets::Number),
    // /LUM, /SAT, /MUL and /GAM: factors for the colours
    (0x4ac168, 0x4ac160, 3, 0x4ac0e0, Sets::Hundredth),
    (0x4ac158, 0x4ac150, 4, 0x4ac0d8, Sets::Hundredth),
    (0x4ac148, 0x4ac140, 4, 0x4ac0f0, Sets::Hundredth),
    (0x4ac138, 0x4ac130, 4, 0x4ac0e8, Sets::Hundredth),
];

pub fn read_words(w: &mut World, command_line: u32) {
    for (capitals, small, length, value, sets) in WORDS {
        let found = [capitals, small].into_iter().map(|word| w.out.str_str(w.m, command_line, word)).find(|at| *at != 0);
        let Some(at) = found else { continue };
        if let Sets::One = sets {
            w.m.set_i32(value, 1);
            continue;
        }
        // The original skips one letter too few of /LUM and so never finds its number.
        let number = w.out.str_atoi(w.m, at + length) as i32;
        match sets {
            Sets::Hundredth => w.m.set_f64(value, number as f64 * 0.01),
            _ => w.m.set_i32(value, number),
        }
    }
}
