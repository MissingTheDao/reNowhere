//! The music: each room has its track. It comes from a file and starts again at its end.
use super::super::object::{view, Object};
use super::super::script::fields::fixed;
use super::super::{better, World};
use super::device::{device, files, Space};
use super::streams::{self, MUSIC};
use super::{clear, system, MUSIC_VOLUME};
use crate::mem::Mem;

/// Below this volume there is neither music nor speech.
pub const HEARD_FROM: i32 = 50;

/// The number of the open file, and the track that is in it.
const FILE: u32 = 0x4abf90;
const TRACK: u32 = 0x4abf94;
/// The track that should be heard; 0 = none.
const WANTED: u32 = 0x4b39d4;
/// No track may have a number above this one.
const LAST_TRACK: u32 = 0x4abf78;
const ROOMS: u32 = 0x4b3a20;
const ROOM_COUNT: u32 = 0x4b3652;
const MOST_ROOMS: i16 = 40;
/// Which of the rooms the track was chosen by, 0 = none yet.
const CHOSEN_BY: u32 = 0x54efc4;
const LAST_ROOM: u32 = 0x4b3b76;
/// The music is softer because somebody speaks. The tracks do not change then.
const MADE_SOFTER: u32 = 0x4b28c8;

view! {
    /// The track of a room. The second one follows when the first has ended.
    RoomTrack {
        room, set_room: u8 at 0;
        track, set_track: u8 at 1;
        next_track, set_next_track: u8 at 2;
    }
}

impl RoomTrack {
    const SIZE: u32 = 3;

    fn at(i: u32) -> RoomTrack {
        RoomTrack(ROOMS + RoomTrack::SIZE * i)
    }
}

/// Before a level is read.
pub fn forget_rooms(m: &mut Mem) {
    clear(m, ROOMS, MOST_ROOMS as u32 * RoomTrack::SIZE);
    m.set_u16(ROOM_COUNT, 0);
    m.set_u8(WANTED, 0);
}

/// One room of the level's file. With too many of them the program ends.
pub fn add_room(m: &mut Mem, from: u32) {
    let count = m.i16(ROOM_COUNT);
    if count == MOST_ROOMS {
        m.set_u32(fixed::RUNNING, 0);
        return;
    }
    m.set_i16(ROOM_COUNT, count + 1);
    m.move_bytes(RoomTrack::at(count as u32).0, from, RoomTrack::SIZE);
}

pub fn allow_all_tracks(m: &mut Mem) {
    const LAST: i32 = 40;
    m.set_i32(LAST_TRACK, LAST);
}

/// At the start of a level.
pub fn reset(m: &mut Mem) {
    allow_all_tracks(m);
    m.set_u8(MADE_SOFTER, 0);
}

pub fn is_heard(m: &Mem) -> bool {
    m.i32(MUSIC_VOLUME) >= HEARD_FROM
}

/// A track that is not there is replaced by the last but one.
fn allowed(m: &Mem, track: u8) -> u8 {
    let last = m.i32(LAST_TRACK);
    if last < track as i32 { (last - 1) as u8 } else { track }
}

/// Once a step: the track of the room Bugs is in now. In a room without one there is silence.
pub fn choose(w: &mut World) {
    if w.m.u8(fixed::SPEECH) != 0 || !is_heard(w.m) {
        return;
    }
    let m = &mut *w.m;
    let room = Object::player(m).room(m);
    let count = m.i16(ROOM_COUNT).max(0) as u32;
    let Some(here) = (0..count).map(RoomTrack::at).find(|r| r.room(m) as u16 == room as u16) else {
        m.set_u8(WANTED, 0);
        start(w, 0);
        return;
    };
    if m.i16(LAST_ROOM) == room {
        return;
    }
    // The wanted track is taken with a sign here: one from 128 on would begin anew in each of its rooms.
    let wanted = m.u8(WANTED) as i8 as i32;
    if wanted == here.track(m) as i32 && wanted == here.next_track(m) as i32 {
        m.set_i16(LAST_ROOM, room);
        return;
    }
    if m.u8(MADE_SOFTER) != 0 {
        return;
    }
    m.set_u32(CHOSEN_BY, here.0);
    m.set_i16(LAST_ROOM, room);
    let track = here.track(m);
    if allowed(m, track) != track {
        let instead = allowed(m, track);
        here.set_track(m, instead);
        here.set_next_track(m, instead);
    }
    let track = here.track(m);
    m.set_u8(WANTED, track);
    start(w, track as i8 as i32);
}

/// If the music has stopped, the next track of the room begins.
pub fn go_on(w: &mut World) {
    if is_quiet_in_pause(w.m) {
        return;
    }
    let m = &mut *w.m;
    let room = RoomTrack(m.u32(CHOSEN_BY));
    if MUSIC.plays(m) != 0 || m.i32(LAST_TRACK) == 0 || room.0 == 0 {
        return;
    }
    let track = allowed(m, room.next_track(m));
    room.set_next_track(m, track);
    m.set_u8(WANTED, track);
    start(w, track as i32);
}

/// One of the player's sound fixes. While somebody speaks, the track of a new room is only noted. If the player skips the speech, the original goes
/// on with the loaded track, that of the last level even, until the next pause. Here the noted one begins.
pub fn find_lost_track(w: &mut World) {
    if let Some(track) = lost_track(w.m) {
        start(w, track);
    }
}

fn lost_track(m: &Mem) -> Option<i32> {
    if !better::now().sound_fixes || m.i16(fixed::LEAVE) != 0 || device(m).is_none() || !is_heard(m) {
        return None;
    }
    let is_silent = m.u8(fixed::FADE) != 0 || m.u8(fixed::SPEECH) != 0;
    let has_stopped = MUSIC.buffer(m).is_some() && MUSIC.plays(m) == 0 && m.u32(CHOSEN_BY) != 0;
    let (loaded, wanted) = (m.i32(TRACK), m.u8(WANTED) as i32);
    (!is_silent && has_stopped && loaded != 0 && wanted != 0 && loaded != wanted).then_some(wanted)
}

/// The track that is loaded goes on, after a pause or a speech.
pub fn restart(w: &mut World) {
    let track = w.m.i32(TRACK);
    start(w, track);
}

/// Lets a track be heard. If it is the loaded one, its buffer is filled; this is what keeps the music going, each step. While the picture is dark or
/// somebody speaks, and with track 0, the music stops.
pub fn start(w: &mut World, track: i32) {
    let space = Space::new(w.m, 0x100);
    if !system::is_ready(w) || !is_heard(w.m) || is_quiet_in_pause(w.m) {
        return;
    }
    let has_buffer = MUSIC.buffer(w.m).is_some();
    if is_dark(w.m) || w.m.u8(fixed::SPEECH) != 0 || track == 0 {
        streams::stop(w, MUSIC);
        return;
    }
    let goes_on = has_buffer && w.m.i32(TRACK) == track && streams::fill(w, MUSIC, None, None);
    if !goes_on {
        if has_buffer {
            streams::stop(w, MUSIC);
            // Even if there is none, as after a file that could not be opened.
            let file = w.m.u32(FILE);
            w.out.fd_close(w.m, file);
            w.m.set_u32(FILE, files::NONE);
        }
        load(w, track, space.at(0));
    }
    streams::play(w, MUSIC);
}

/// While it gets dark or light the original throws the music away, so it begins anew after each death. Improved, that is only so on the way to
/// another level.
fn is_dark(m: &Mem) -> bool {
    /// 0 = the picture gets dark or light between two levels
    const LEVEL_RUNS: u32 = 0x45f2ac;
    m.u8(fixed::FADE) != 0 && !(better::now().music_plays_on && m.u8(LEVEL_RUNS) != 0)
}

/// In each step of the pause the original lets the music begin and stops it again, and while the last page closes it is heard. The title has no pause.
fn is_quiet_in_pause(m: &Mem) -> bool {
    const HAS_NO_PAUSE: u32 = 0x4b2260;
    const PAUSE: u32 = 0x4b226c;
    better::now().music_plays_on && m.u8(HAS_NO_PAUSE) == 0 && m.u8(PAUSE) != 0
}

/// Opens the file of a track and fills the buffer. `name`: room for its name.
fn load(w: &mut World, track: i32, name: u32) {
    const NAME: u32 = 0x4abfa0;
    streams::stop(w, MUSIC);
    w.m.set_i32(TRACK, 0);
    w.out.fmt_sprintf(w.m, name, NAME, &[track as u32]);
    let file = files::open(w, name);
    w.m.set_u32(FILE, file);
    if file == files::NONE {
        return;
    }
    let length = files::length(w, file).wrapping_mul(streams::file_align(w.m));
    streams::begin(w, MUSIC, length, file, true);
    use_volume(w);
    w.m.set_i32(TRACK, track);
}

/// The music takes the volume the player has set.
pub fn use_volume(w: &mut World) {
    if let Some(buffer) = MUSIC.buffer(w.m) {
        let volume = (w.m.i32(MUSIC_VOLUME) - 100) * 100;
        buffer.set_volume(w, volume);
    }
}

pub fn pause(w: &mut World) {
    if device(w.m).is_some() && MUSIC.buffer(w.m).is_some() {
        streams::pause(w, MUSIC);
    }
}

/// Buffer and file are given back.
pub fn close(w: &mut World) {
    streams::release(w, MUSIC);
    files::close(w, FILE);
}

#[cfg(test)]
mod tests {
    use super::super::super::better::{set, Better};
    use super::super::device::DEVICE;
    use super::*;

    const LOADED: i32 = 3;
    const NOTED: u8 = 7;

    /// The speech is over, the music has stopped, and the room wants another track than the loaded one.
    fn memory() -> Mem {
        let mut m = Mem::default();
        for (a, n) in [(0x4a_b000, 0x1000), (0x4b_1000, 0x3000), (0x54_e000, 0x6000), (0x9c_a000, 0x1000)] {
            m.add(a, vec![0; n]);
        }
        m.set_u32(DEVICE, 1);
        m.set_i32(MUSIC_VOLUME, HEARD_FROM);
        MUSIC.set_buffer_address(&mut m, 1);
        m.set_u32(CHOSEN_BY, ROOMS);
        m.set_i32(TRACK, LOADED);
        m.set_u8(WANTED, NOTED);
        set(Better { sound_fixes: true, ..Better::ORIGINAL });
        m
    }

    #[test]
    fn the_noted_track_is_found_after_a_speech() {
        let m = memory();
        assert_eq!(lost_track(&m), Some(NOTED as i32));
        set(Better::ORIGINAL);
        assert_eq!(lost_track(&m), None);
    }

    #[test]
    fn nothing_is_lost_otherwise() {
        let cases: [(&str, fn(&mut Mem)); 10] = [
            ("the level ends", |m| m.set_i16(fixed::LEAVE, 1)),
            ("no device", |m| m.set_u32(DEVICE, 0)),
            ("too soft", |m| m.set_i32(MUSIC_VOLUME, HEARD_FROM - 1)),
            ("the picture is dark", |m| m.set_u8(fixed::FADE, 1)),
            ("somebody speaks", |m| m.set_u8(fixed::SPEECH, 1)),
            ("no buffer", |m| MUSIC.set_buffer_address(m, 0)),
            ("the music plays", |m| MUSIC.set_plays(m, 1)),
            ("no room has chosen", |m| m.set_u32(CHOSEN_BY, 0)),
            ("a room without music", |m| m.set_u8(WANTED, 0)),
            ("it is the loaded one", |m| m.set_u8(WANTED, LOADED as u8)),
        ];
        for (why, change) in cases {
            let mut m = memory();
            change(&mut m);
            assert_eq!(lost_track(&m), None, "{why}");
        }
        let mut m = memory();
        m.set_i32(TRACK, 0);
        assert_eq!(lost_track(&m), None, "nothing is loaded");
    }

    #[test]
    fn it_plays_on_in_the_dark_of_a_level_but_not_on_the_way_to_the_next() {
        const LEVEL_RUNS: u32 = 0x45_f2ac;
        let mut m = memory();
        m.add(LEVEL_RUNS & !0xfff, vec![0; 0x1000]);
        for (improved, level_runs, dark) in [(false, 1, true), (true, 1, false), (true, 0, true), (false, 0, true)] {
            set(Better { music_plays_on: improved, ..Better::ORIGINAL });
            m.set_u8(LEVEL_RUNS, level_runs);
            m.set_u8(fixed::FADE, 1);
            assert_eq!(is_dark(&m), dark, "{improved} {level_runs}");
            m.set_u8(fixed::FADE, 0);
            assert!(!is_dark(&m));
        }
    }

    #[test]
    fn the_pause_is_quiet_and_the_title_is_not() {
        let mut m = memory();
        for (improved, title, pause, quiet) in [(true, 0, 1, true), (true, 0, 2, true), (true, 0, 0, false), (true, 1, 1, false), (false, 0, 1, false)] {
            set(Better { music_plays_on: improved, ..Better::ORIGINAL });
            m.set_u8(0x4b_2260, title);
            m.set_u8(0x4b_226c, pause);
            assert_eq!(is_quiet_in_pause(&m), quiet, "{improved} {title} {pause}");
        }
    }
}
