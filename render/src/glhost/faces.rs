//! What the port does to a face of the game before it goes to the graphics card: its look, its corners, and who made it (0.5.0, `crate::direct`).
//! The same settings as in `exec`, which gets every corner as a call of OpenGL; that way goes when this one has proved itself.
use super::*;
use crate::direct::{Face, Picture};
use retro_gl11::state::PipelineKey;
use sim::game::picture::drawing::{gl, Look};
use std::sync::atomic::Ordering::Relaxed;

const ALWAYS: u32 = 0x207;
const NEARER_OR_EQUAL: u32 = 0x203;

/// The store of corners.
const STORE: std::ops::Range<u32> = 0x734de0..0x7bd960;

/// What is asked once for a texture.
#[derive(Clone, Copy, Default)]
struct Art { notice: bool, logo: Option<crate::titlelogo::Span>, plaque: bool, panel: bool, own_colours: bool, hidden: bool, variant: bool, size: (u32, u32) }

impl Art {
    fn of(mem: &Mem, texture: u32) -> Art {
        let deep = sim::features::on(sim::features::Feature::TitleLogoDepth) && sim::env_var!("PLAQUEDEPTH").as_deref() != Ok("0");
        let plaque = deep && set_has(&PLAQUES, texture);
        let size = if plaque { PLAQUE_WH.lock().unwrap().iter().find(|e| e.0 == texture).map_or((128, 128), |e| (e.1, e.2)) } else { (0, 0) };
        Art { notice: set_has(&NOTICES, texture), logo: None, plaque, panel: set_has(&PANELS, texture), own_colours: set_has(&PACKED, texture), hidden: hide_panel(texture),
              variant: variant_mode(mem, texture) >= 0, size }
    }
}

/// A plaque shows its whole texture, up to the middle of the points at the edge.
fn whole(place: f32, points: u32) -> f32 {
    let half = 0.5 / points as f32;
    if place <= f32::from_bits(0x3c909071) { half } else if place >= f32::from_bits(0x3f7b7b7c) { 1.0 - half } else { place }
}

/// Where on its texture a corner is; on our logo exactly, not as the game has rounded it.
fn on_logo(art: &Art, c: &crate::direct::Corner) -> [f32; 2] {
    art.logo.map_or(c.in_texture, |logo| [logo.widen(c.place).1, c.in_texture[1]])
}

impl GlHost {
    /// Adds the lists of a picture to these. `log`: PIECELOG gets every face as it is drawn here.
    pub(crate) fn draw_faces(&mut self, mem: &Mem, picture: &Picture, log: bool, (v, ops): (&mut Vec<Vertex>, &mut Vec<Op>)) {
        let mut now: Option<Look> = None;
        let mut art = Art::default();
        let recorded = self.rec_mode && self.rec_window;
        // the title's logo is looked at as a whole first
        let logo = if LOGOS.lock().unwrap().is_empty() { None } else {
            crate::titlelogo::Span::of(picture.faces.iter().filter(|f| set_has(&LOGOS, f.look.texture)).flat_map(|f| f.corners[..3 + f.four as usize].iter().map(|c| (c.place, c.in_texture))))
        };
        let (mut depth, mut depths_wanted) = (None, false);
        if picture.ordered {
            self.also(mem, log, "glDepthFunc", &[ALWAYS]);
            self.also(mem, log, "glBlendFunc", &[picture.mixed_by.0, picture.mixed_by.1]);
        }
        crate::direct::lists(&picture.faces, v, ops, |f| {
            // PIECELOG has a face as it is at its begin
            let before = self.state.blend_mode;
            crate::ps1blend::node_blend(self, f.node as i32);
            let at_begin = if picture.is_sorted(&f.look) { before } else { self.state.blend_mode };
            let face_log = log.then_some(at_begin);
            if f.depth.is_some() && f.depth != depth {
                let (compared, left) = f.depth.unwrap();
                self.also(mem, log, "glDepthFunc", &[compared]);
                self.also(mem, log, "glDepthMask", &[left]);
                (depth, depths_wanted) = (f.depth, true);
            }
            if now != Some(f.look) {
                self.look(mem, log, f.look, picture.mixed_by);
                art = Art::of(mem, self.state.bound_texture());
                if set_has(&LOGOS, f.look.texture) { art.logo = logo; }
                now = Some(f.look);
            }
            if recorded { self.record(mem, f, &art, face_log); None } else { self.shown(mem, f, &art, face_log) }
        });
        if depths_wanted { self.also(mem, log, "glDepthMask", &[1]); }
        if picture.ordered { self.also(mem, log, "glDepthFunc", &[NEARER_OR_EQUAL]); }
        // as the old way leaves OpenGL behind: what is drawn next (menus, a whole picture) does not set everything itself
        for what in [gl::TEXTURES, gl::ALPHA_TEST, gl::BLEND] { self.also(mem, log, "glEnable", &[what]); }
        self.also(mem, log, "glBlendFunc", &[gl::SOURCE_ALPHA, gl::ONE_MINUS_SOURCE_ALPHA]);
        if let Some(&texture) = picture.on_top.last() { self.also(mem, log, "glBindTexture", &[gl::TEXTURES, texture]); }
        if let Some((colour, place)) = picture.leaves() {
            self.also(mem, log, "glColor4f", &colour.map(f32::to_bits));
            if let Some(place) = place { self.also(mem, log, "glTexCoord2f", &place.map(f32::to_bits)); }
        }
    }

    /// A setting of OpenGL's, which the old way's drawings after ours still go by.
    fn also(&mut self, mem: &Mem, log: bool, name: &str, with: &[u32]) {
        if log { self.log_piece(mem, name, with); }
        if BBGPU.load(Relaxed) { self.bbrec.get_or_insert_with(Default::default).call(name, with, None); }
        self.exec(mem, name, with);
    }

    fn look(&mut self, mem: &Mem, log: bool, look: Look, mixed_by: (u32, u32)) {
        for (what, on) in [(gl::TEXTURES, look.texture != 0), (gl::BLEND, look.mixed), (gl::ALPHA_TEST, look.clear_left_out)] {
            self.also(mem, log, if on { "glEnable" } else { "glDisable" }, &[what]);
        }
        if look.mixed { self.also(mem, log, "glBlendFunc", &[mixed_by.0, mixed_by.1]); }
        if look.texture != 0 { self.also(mem, log, "glBindTexture", &[gl::TEXTURES, look.texture]); }
    }

    fn owner(&self, at: u32) -> crate::piecelog::Owner {
        if !STORE.contains(&at) || (at - STORE.start) & 15 != 0 { return crate::piecelog::Owner { tag: 15, ..Default::default() }; }
        let i = ((at - STORE.start) >> 4) as usize;
        crate::piecelog::Owner { obj: self.pool_obj.get(i).copied().unwrap_or(0), local: self.pool_local.get(i).copied().unwrap_or(0),
            tag: self.pool_tag.get(i).copied().unwrap_or(0), kind: self.pool_kind.get(i).copied().unwrap_or(0) }
    }

    /// The corners as the card gets them, and the look they are drawn with. None: nothing of the face is shown.
    fn shown(&mut self, mem: &Mem, f: &Face, art: &Art, log: Option<u8>) -> Option<(PipelineKey, [Vertex; 4])> {
        use sim::features::{on, Feature};
        let n = 3 + f.four as usize;
        let owners: [crate::piecelog::Owner; 4] = std::array::from_fn(|k| if k < n { self.owner(f.corners[k].at) } else { Default::default() });
        // letters that our own menus stand for
        let letters_hidden = crate::menuhost::HIDE_TEXT.load(Relaxed) || crate::menuhost::PAUSE_HIDE.load(Relaxed);
        if letters_hidden && owners[..n].iter().any(|o| o.tag == 7) { return None; }
        let places = self.places(mem, f, art, &owners);
        if let Some(mode) = log { self.log_face(f, mode, &places, &owners); }
        if art.hidden { return None; }

        let base = self.state.current_key();
        let (mut writes_depth, mut in_front, mut scale) = (base.depth_write, false, self.state.color_scale);
        let corners = std::array::from_fn(|k| {
            if k >= n { return Vertex { pos: [0.0; 3], uv: [0.0; 2], color: [0.0; 4], src: u32::MAX }; }
            let (c, o) = (&f.corners[k], &owners[k]);
            let [x, y, mut z] = places[k];
            // a thing that lies flat on the ground: nearer to the eye, and nothing behind it is hidden by it
            let flat = if o.obj > 0 && o.obj & 3 == 1 && crate::decal::on() { crate::decal::is_decal(mem, &self.pool_obj, o.obj, DLF.load(Relaxed)) } else { None };
            if let Some(d) = flat {
                z = crate::decal::pulled(x, y, z, d);
                writes_depth = false;
            } else if z < 0.0 && f.look.mixed && crate::decal::trans_on() && (art.variant || c.colour[3] < 1.0) {
                // glows and the like
                z = crate::decal::pulled(x, y, z, crate::decal::TRANS_PULL);
                writes_depth = false;
            }
            // the title's logo and its menu panel
            let panel_of_ours = on(Feature::TitleInputV2) && art.panel;
            if z < 0.0 && art.plaque && !panel_of_ours {
                z *= crate::menudraw::PLAQUE_DEPTH;
                scale = 1.0;
                in_front = true;
            }
            if z < 0.0 && panel_of_ours { z *= crate::menudraw::PANEL_PS1_DEPTH; }
            let (mut colour, mut uv) = (c.colour, on_logo(art, c));
            if art.plaque {
                let bright = if art.panel && !art.own_colours { 255.0 / 128.0 } else { 1.0 };
                colour = [bright, bright, bright, colour[3]];
                uv = [whole(uv[0], art.size.0), whole(uv[1], art.size.1)];
            }
            if self.state.fade < 1.0 { colour[3] *= self.state.fade.max(0.0); }
            // pictures and the bar at the edge keep their colours
            if scale != 1.0 && z != 0.0 && o.obj & 3 < 2 { for part in &mut colour[..3] { *part *= scale; } }
            let src = if self.layers_on { self.layer_keys.push(if o.obj != 0 { (o.obj as u64) << 16 | o.local as u64 } else { 0 }); self.layer_keys.len() as u32 - 1 } else { u32::MAX };
            Vertex { pos: self.state.vertex_transform(x, y, z), uv, color: colour, src }
        });
        Some((PipelineKey { depth_write: writes_depth, depth_test: base.depth_test.filter(|_| !in_front), ..base }, corners))
    }

    /// Where the corners are; the bar behind the title's notice goes over the whole width, and our logo is wider than the game's.
    fn places(&self, mem: &Mem, f: &Face, art: &Art, owners: &[crate::piecelog::Owner; 4]) -> [[f32; 3]; 4] {
        let mut places: [[f32; 3]; 4] = std::array::from_fn(|k| {
            let c = &f.corners[k];
            let local = owners[k].local as i32;
            if k < 3 + f.four as usize && art.notice && STORE.contains(&c.at) && (0..4).contains(&local) {
                let across = c.at.wrapping_add_signed(16 * (3 - 2 * local));
                return crate::menudraw::notice_corner(c.place, [0, 4, 8].map(|o| mem.f32(across + o)));
            }
            c.place
        });
        if let Some(logo) = art.logo { places = places.map(|p: [f32; 3]| logo.widen(p).0); }
        places
    }

    /// Modern's renderer gets the faces as the game made them; what it needs besides is taken from the picture's first ones.
    fn record(&mut self, mem: &Mem, f: &Face, art: &Art, log: Option<u8>) {
        /// the owner's marks: not in the fog, far background
        const NO_FOG: u8 = 0x20;
        const BACKGROUND: u8 = 0x10;
        const MODEL: u8 = 1;
        let n = 3 + f.four as usize;
        let owners: [crate::piecelog::Owner; 4] = std::array::from_fn(|k| if k < n { self.owner(f.corners[k].at) } else { Default::default() });
        let letters_hidden = crate::menuhost::HIDE_TEXT.load(Relaxed) || crate::menuhost::PAUSE_HIDE.load(Relaxed);
        if letters_hidden && owners[..n].iter().any(|o| o.tag == 7) { return; }
        let places = self.places(mem, f, art, &owners);
        if let Some(mode) = log { self.log_face(f, mode, &places, &owners); }
        if owners[0].kind & 0x0f == MODEL && self.frame_cam.is_none() { self.frame_cam = Some(crate::decal::camera_words(mem)); }
        if places[0][2] < 0.0 && self.frame_fog_d.is_none() { self.frame_fog_d = Some(sim::game::picture::eye::distance::of_level(mem)); }
        let corners: [(crate::bbsnap::BbVert, Option<[f32; 2]>); 4] = std::array::from_fn(|k| {
            let (c, o, [x, y, z]) = (&f.corners[k], &owners[k], places[k]);
            let [r, g, b, left] = c.colour;
            let fl = (o.kind & NO_FOG != 0) as u8 * crate::bbsnap::VF_NOFOG | (o.kind & BACKGROUND != 0) as u8 * crate::bbsnap::VF_SKY;
            (crate::bbsnap::BbVert { x, y, z, rgba: crate::bbsnap::pack_rgba(r, g, b, left), obj: o.obj, local: if o.obj != 0 { o.local } else { 0 }, tag: o.tag, fl, ..Default::default() },
             f.look.fades.then_some(on_logo(art, c)))
        });
        self.bbrec.get_or_insert_with(Default::default).face(&corners[..n]);
    }

    fn log_face(&self, f: &Face, mode: u8, places: &[[f32; 3]; 4], owners: &[crate::piecelog::Owner; 4]) {
        let host = [mode as u32, self.state.color_scale.to_bits(), self.state.xscale3d.to_bits()];
        crate::piecelog::call("glBegin", &[if f.four { gl::QUADS } else { gl::TRIANGLES }], host);
        for k in 0..3 + f.four as usize {
            let c = &f.corners[k];
            if f.look.fades {
                crate::piecelog::call("glColor4f", &c.colour.map(f32::to_bits), host);
                crate::piecelog::call("glTexCoord2f", &c.in_texture.map(f32::to_bits), host);
            } else {
                crate::piecelog::call("glColor3f", &c.colour.map(f32::to_bits), host);
            }
            crate::piecelog::vertex(places[k], owners[k]);
        }
        crate::piecelog::call("glEnd", &[], host);
    }

    /// The end of the game's drawing (glFlush): the faces that wait are drawn; with DRAWCHECK they are only made, to be compared at the swap.
    pub(crate) fn draw_waiting(&mut self, mem: &Mem) {
        while let Some(picture) = crate::direct::next_waiting() {
            self.draw_picture(mem, &picture);
            crate::direct::done(picture);
        }
    }

    fn draw_picture(&mut self, mem: &Mem, picture: &Picture) {
        let mut own = crate::lists::Pair::default();
        if self.rec_mode && self.rec_window {
            // recorded, so no lists are made
            if !crate::direct::checking() { self.draw_faces(mem, picture, crate::piecelog::on(), (&mut own.0, &mut own.1)); return; }
            // the same once more into a recorder as it was before the old way drew
            let old = std::mem::replace(&mut self.bbrec, self.before.take());
            let kept = (self.frame_cam.take(), self.frame_fog_d.take());
            self.draw_faces(mem, picture, false, (&mut own.0, &mut own.1));
            let mine = std::mem::replace(&mut self.bbrec, old);
            let same = kept == (self.frame_cam, self.frame_fog_d);
            (self.frame_cam, self.frame_fog_d) = kept;
            if let (Some(old), Some(mine)) = (&self.bbrec, &mine) { crate::direct::check_recorder(picture.faces.len(), same, old, mine); }
        } else if crate::direct::checking() {
            let keys = self.layer_keys.len();
            self.draw_faces(mem, picture, false, (&mut own.0, &mut own.1));
            self.layer_keys.truncate(keys);
            crate::direct::compare_later(picture.faces.len(), own);
        } else {
            let mut store = std::mem::take(&mut self.direct);
            store.add(self.state.split_point(), |v, ops| self.draw_faces(mem, picture, crate::piecelog::on(), (v, ops)));
            self.direct = store;
        }
    }
}
