//! Snapshot stream recording for the deterministic BBGPU benchmark (BBSNAPREC / BBBENCH in rplay): the render thread's
//! texture and step messages with their arrival times, so every run draws the same frames. Local-model draft, reviewed.
use std::fs::File;
use std::io::{Write, BufWriter, Result, Error, ErrorKind};
use crate::bbsnap::{BbPrim, BbState, BbVert, Snapshot};

pub enum Msg {
    Tex { name: u32, w: u32, h: u32, rgba: Vec<u8> },
    Del(u32),
    Rec { t: f64, cam: [i32; 6], base: Option<(u32, u32)>, xs: f32, cam8: Option<[u32; 8]>, hz: (u32, i32, u32), build: u32, title: Vec<u64>, snap: Option<Box<crate::bbsnap::Snapshot>> },
}

pub struct Writer { w: BufWriter<File> }

impl Writer {
    pub fn create(path: &str) -> Result<Writer> {
        let file = File::create(path)?;
        let w = BufWriter::new(file);
        Ok(Writer { w })
    }

    fn put_u32(&mut self, v: u32) -> Result<()> {
        self.w.write_all(&v.to_le_bytes())
    }

    fn put_u64(&mut self, v: u64) -> Result<()> {
        self.w.write_all(&v.to_le_bytes())
    }

    fn put_f32(&mut self, v: f32) -> Result<()> {
        self.w.write_all(&v.to_le_bytes())
    }

    fn put_f64(&mut self, v: f64) -> Result<()> {
        self.w.write_all(&v.to_le_bytes())
    }

    /// writes the buffered messages out (a run may end by a signal)
    pub fn flush(&mut self) -> Result<()> { self.w.flush() }

    fn put_u16(&mut self, v: u16) -> Result<()> {
        self.w.write_all(&v.to_le_bytes())
    }

    fn put_i32(&mut self, v: i32) -> Result<()> {
        self.w.write_all(&v.to_le_bytes())
    }

    fn put_u8(&mut self, v: u8) -> Result<()> {
        self.w.write_all(&[v])
    }

    fn put_bool(&mut self, v: bool) -> Result<()> {
        self.put_u8(if v { 1 } else { 0 })
    }

    fn put_vec_u8(&mut self, v: &[u8]) -> Result<()> {
        self.put_u32(v.len() as u32)?;
        self.w.write_all(v)
    }

    fn put_vec_u32(&mut self, v: &[u32]) -> Result<()> {
        self.put_u32(v.len() as u32)?;
        for &x in v {
            self.put_u32(x)?;
        }
        Ok(())
    }

    fn put_vec_u64(&mut self, v: &[u64]) -> Result<()> {
        self.put_u32(v.len() as u32)?;
        for &x in v {
            self.put_u64(x)?;
        }
        Ok(())
    }

    fn put_vec_i8(&mut self, v: &[i8]) -> Result<()> {
        self.put_u32(v.len() as u32)?;
        for &x in v {
            self.w.write_all(&[x as u8])?;
        }
        Ok(())
    }

    fn put_vec_vert(&mut self, v: &[BbVert]) -> Result<()> {
        self.put_u32(v.len() as u32)?;
        for vert in v {
            self.put_f32(vert.x)?;
            self.put_f32(vert.y)?;
            self.put_f32(vert.z)?;
            self.put_f32(vert.u)?;
            self.put_f32(vert.v)?;
            self.put_u32(vert.rgba)?;
            self.put_u32(vert.obj)?;
            self.put_u16(vert.local)?;
            self.put_u8(vert.tag)?;
            self.put_u8(vert.fl)?;
        }
        Ok(())
    }

    fn put_vec_prim(&mut self, v: &[BbPrim]) -> Result<()> {
        self.put_u32(v.len() as u32)?;
        for prim in v {
            self.put_u32(prim.first)?;
            self.put_u16(prim.state)?;
            self.put_u8(prim.nverts)?;
        }
        Ok(())
    }

    fn put_vec_state(&mut self, v: &[BbState]) -> Result<()> {
        self.put_u32(v.len() as u32)?;
        for state in v {
            self.put_u32(state.caps)?;
            self.put_u32(state.tex)?;
            self.put_u32(state.bsrc)?;
            self.put_u32(state.bdst)?;
            self.put_u32(state.afunc)?;
            self.put_u32(state.dfunc)?;
            self.put_u32(state.shade)?;
            self.put_f32(state.aref)?;
            for &x in &state.ortho {
                self.put_f64(x)?;
            }
        }
        Ok(())
    }

    fn put_snapshot(&mut self, s: &Snapshot) -> Result<()> {
        self.put_vec_vert(&s.verts)?;
        self.put_vec_prim(&s.prims)?;
        self.put_vec_state(&s.states)?;
        self.put_bool(s.overflow)?;
        self.put_u32(s.build)?;
        self.put_u32(s.level_gen)?;
        match s.cam8 {
            Some(v) => {
                self.put_u8(1)?;
                for &x in &v {
                    self.put_u32(x)?;
                }
            }
            None => self.put_u8(0)?,
        }
        for &x in &s.ply {
            self.put_f64(x)?;
        }
        for &x in &s.pu_d {
            self.put_f64(x)?;
        }
        self.put_vec_u32(&s.pu_parts)?;
        self.put_vec_i8(&s.variants)?;
        self.put_f64(s.fog_d)?;
        self.put_f64(s.fcull)?;
        match s.level {
            Some(v) => {
                self.put_u8(1)?;
                self.put_u32(v)?;
            }
            None => self.put_u8(0)?,
        }
        self.put_bool(s.paused)?;
        Ok(())
    }

    pub fn put(&mut self, m: &Msg) -> Result<()> {
        match m {
            Msg::Tex { name, w, h, rgba } => {
                self.put_u8(0)?;
                self.put_u32(*name)?;
                self.put_u32(*w)?;
                self.put_u32(*h)?;
                self.put_vec_u8(rgba)?;
            }
            Msg::Del(id) => {
                self.put_u8(1)?;
                self.put_u32(*id)?;
            }
            Msg::Rec { t, cam, base, xs, cam8, hz, build, title, snap } => {
                self.put_u8(2)?;
                self.put_f64(*t)?;
                for &x in cam {
                    self.put_i32(x)?;
                }
                match base {
                    Some((a, b)) => {
                        self.put_u8(1)?;
                        self.put_u32(*a)?;
                        self.put_u32(*b)?;
                    }
                    None => self.put_u8(0)?,
                }
                self.put_f32(*xs)?;
                match cam8 {
                    Some(v) => {
                        self.put_u8(1)?;
                        for &x in v {
                            self.put_u32(x)?;
                        }
                    }
                    None => self.put_u8(0)?,
                }
                self.put_u32(hz.0)?;
                self.put_i32(hz.1)?;
                self.put_u32(hz.2)?;
                self.put_u32(*build)?;
                self.put_vec_u64(title)?;
                match snap {
                    Some(s) => {
                        self.put_u8(1)?;
                        self.put_snapshot(s)?;
                    }
                    None => self.put_u8(0)?,
                }
            }
        }
        Ok(())
    }
}

fn get_u32(buf: &[u8], cursor: &mut usize) -> Result<u32> {
    if *cursor + 4 > buf.len() {
        return Err(Error::new(ErrorKind::InvalidData, "unexpected end of data"));
    }
    let result = u32::from_le_bytes([buf[*cursor], buf[*cursor + 1], buf[*cursor + 2], buf[*cursor + 3]]);
    *cursor += 4;
    Ok(result)
}

fn get_u64(buf: &[u8], cursor: &mut usize) -> Result<u64> {
    if *cursor + 8 > buf.len() {
        return Err(Error::new(ErrorKind::InvalidData, "unexpected end of data"));
    }
    let result = u64::from_le_bytes([
        buf[*cursor], buf[*cursor + 1], buf[*cursor + 2], buf[*cursor + 3],
        buf[*cursor + 4], buf[*cursor + 5], buf[*cursor + 6], buf[*cursor + 7]
    ]);
    *cursor += 8;
    Ok(result)
}

fn get_f32(buf: &[u8], cursor: &mut usize) -> Result<f32> {
    if *cursor + 4 > buf.len() {
        return Err(Error::new(ErrorKind::InvalidData, "unexpected end of data"));
    }
    let result = f32::from_le_bytes([buf[*cursor], buf[*cursor + 1], buf[*cursor + 2], buf[*cursor + 3]]);
    *cursor += 4;
    Ok(result)
}

fn get_f64(buf: &[u8], cursor: &mut usize) -> Result<f64> {
    if *cursor + 8 > buf.len() {
        return Err(Error::new(ErrorKind::InvalidData, "unexpected end of data"));
    }
    let result = f64::from_le_bytes([
        buf[*cursor], buf[*cursor + 1], buf[*cursor + 2], buf[*cursor + 3],
        buf[*cursor + 4], buf[*cursor + 5], buf[*cursor + 6], buf[*cursor + 7]
    ]);
    *cursor += 8;
    Ok(result)
}

fn get_u8(buf: &[u8], cursor: &mut usize) -> Result<u8> {
    if *cursor >= buf.len() {
        return Err(Error::new(ErrorKind::InvalidData, "unexpected end of data"));
    }
    let result = buf[*cursor];
    *cursor += 1;
    Ok(result)
}

fn get_bool(buf: &[u8], cursor: &mut usize) -> Result<bool> {
    let v = get_u8(buf, cursor)?;
    Ok(v != 0)
}

fn get_vec_u8(buf: &[u8], cursor: &mut usize) -> Result<Vec<u8>> {
    let len = get_u32(buf, cursor)? as usize;
    if *cursor + len > buf.len() {
        return Err(Error::new(ErrorKind::InvalidData, "unexpected end of data"));
    }
    let result = buf[*cursor..*cursor + len].to_vec();
    *cursor += len;
    Ok(result)
}

fn get_vec_u32(buf: &[u8], cursor: &mut usize) -> Result<Vec<u32>> {
    let len = get_u32(buf, cursor)? as usize;
    let mut result = Vec::with_capacity(len);
    for _ in 0..len {
        result.push(get_u32(buf, cursor)?);
    }
    Ok(result)
}

fn get_vec_u64(buf: &[u8], cursor: &mut usize) -> Result<Vec<u64>> {
    let len = get_u32(buf, cursor)? as usize;
    let mut result = Vec::with_capacity(len);
    for _ in 0..len {
        result.push(get_u64(buf, cursor)?);
    }
    Ok(result)
}

fn get_vec_i8(buf: &[u8], cursor: &mut usize) -> Result<Vec<i8>> {
    let len = get_u32(buf, cursor)? as usize;
    let mut result = Vec::with_capacity(len);
    for _ in 0..len {
        let v = get_u8(buf, cursor)? as i8;
        result.push(v);
    }
    Ok(result)
}

fn get_vec_vert(buf: &[u8], cursor: &mut usize) -> Result<Vec<BbVert>> {
    let len = get_u32(buf, cursor)? as usize;
    let mut result = Vec::with_capacity(len);
    for _ in 0..len {
        let x = get_f32(buf, cursor)?;
        let y = get_f32(buf, cursor)?;
        let z = get_f32(buf, cursor)?;
        let u = get_f32(buf, cursor)?;
        let v = get_f32(buf, cursor)?;
        let rgba = get_u32(buf, cursor)?;
        let obj = get_u32(buf, cursor)?;
        let local = get_u16(buf, cursor)?;
        let tag = get_u8(buf, cursor)?;
        let fl = get_u8(buf, cursor)?;
        result.push(BbVert { x, y, z, u, v, rgba, obj, local, tag, fl });
    }
    Ok(result)
}

fn get_vec_prim(buf: &[u8], cursor: &mut usize) -> Result<Vec<BbPrim>> {
    let len = get_u32(buf, cursor)? as usize;
    let mut result = Vec::with_capacity(len);
    for _ in 0..len {
        let first = get_u32(buf, cursor)?;
        let state = get_u16(buf, cursor)?;
        let nverts = get_u8(buf, cursor)?;
        result.push(BbPrim { first, state, nverts });
    }
    Ok(result)
}

fn get_vec_state(buf: &[u8], cursor: &mut usize) -> Result<Vec<BbState>> {
    let len = get_u32(buf, cursor)? as usize;
    let mut result = Vec::with_capacity(len);
    for _ in 0..len {
        let caps = get_u32(buf, cursor)?;
        let tex = get_u32(buf, cursor)?;
        let bsrc = get_u32(buf, cursor)?;
        let bdst = get_u32(buf, cursor)?;
        let afunc = get_u32(buf, cursor)?;
        let dfunc = get_u32(buf, cursor)?;
        let shade = get_u32(buf, cursor)?;
        let aref = get_f32(buf, cursor)?;
        let mut ortho = [0.0f64; 6];
        for i in 0..6 {
            ortho[i] = get_f64(buf, cursor)?;
        }
        result.push(BbState { caps, tex, bsrc, bdst, afunc, dfunc, shade, aref, ortho });
    }
    Ok(result)
}

fn get_u16(buf: &[u8], cursor: &mut usize) -> Result<u16> {
    if *cursor + 2 > buf.len() {
        return Err(Error::new(ErrorKind::InvalidData, "unexpected end of data"));
    }
    let result = u16::from_le_bytes([buf[*cursor], buf[*cursor + 1]]);
    *cursor += 2;
    Ok(result)
}

fn get_i32(buf: &[u8], cursor: &mut usize) -> Result<i32> {
    if *cursor + 4 > buf.len() {
        return Err(Error::new(ErrorKind::InvalidData, "unexpected end of data"));
    }
    let result = i32::from_le_bytes([buf[*cursor], buf[*cursor + 1], buf[*cursor + 2], buf[*cursor + 3]]);
    *cursor += 4;
    Ok(result)
}

fn get_snapshot(buf: &[u8], cursor: &mut usize) -> Result<Snapshot> {
    let verts = get_vec_vert(buf, cursor)?;
    let prims = get_vec_prim(buf, cursor)?;
    let states = get_vec_state(buf, cursor)?;
    let overflow = get_bool(buf, cursor)?;
    let build = get_u32(buf, cursor)?;
    let level_gen = get_u32(buf, cursor)?;
    let cam8 = if get_u8(buf, cursor)? != 0 {
        let mut v = [0u32; 8];
        for i in 0..8 {
            v[i] = get_u32(buf, cursor)?;
        }
        Some(v)
    } else {
        None
    };
    let mut ply = [0.0f64; 3];
    for i in 0..3 {
        ply[i] = get_f64(buf, cursor)?;
    }
    let mut pu_d = [0.0f64; 3];
    for i in 0..3 {
        pu_d[i] = get_f64(buf, cursor)?;
    }
    let pu_parts = get_vec_u32(buf, cursor)?;
    let variants = get_vec_i8(buf, cursor)?;
    let fog_d = get_f64(buf, cursor)?;
    let fcull = get_f64(buf, cursor)?;
    let level = if get_u8(buf, cursor)? != 0 {
        Some(get_u32(buf, cursor)?)
    } else {
        None
    };
    let paused = get_bool(buf, cursor)?;
    Ok(Snapshot {
        verts, prims, states, overflow, build, level_gen, cam8, ply, pu_d, pu_parts, variants, fog_d, fcull, level, paused,
        t: 0.0,   // set from the message's time by the benchmark
    })
}

pub fn read_all(path: &str) -> Result<Vec<Msg>> {
    let buf = std::fs::read(path)?;
    let mut cursor = 0;
    let mut result = Vec::new();

    while cursor < buf.len() {
        let tag = get_u8(&buf, &mut cursor)?;
        match tag {
            0 => {
                let name = get_u32(&buf, &mut cursor)?;
                let w = get_u32(&buf, &mut cursor)?;
                let h = get_u32(&buf, &mut cursor)?;
                let rgba = get_vec_u8(&buf, &mut cursor)?;
                result.push(Msg::Tex { name, w, h, rgba });
            }
            1 => {
                let id = get_u32(&buf, &mut cursor)?;
                result.push(Msg::Del(id));
            }
            2 => {
                let t = get_f64(&buf, &mut cursor)?;
                let mut cam = [0i32; 6];
                for i in 0..6 {
                    cam[i] = get_i32(&buf, &mut cursor)?;
                }
                let base = if get_u8(&buf, &mut cursor)? != 0 {
                    let a = get_u32(&buf, &mut cursor)?;
                    let b = get_u32(&buf, &mut cursor)?;
                    Some((a, b))
                } else {
                    None
                };
                let xs = get_f32(&buf, &mut cursor)?;
                let cam8 = if get_u8(&buf, &mut cursor)? != 0 {
                    let mut v = [0u32; 8];
                    for i in 0..8 {
                        v[i] = get_u32(&buf, &mut cursor)?;
                    }
                    Some(v)
                } else {
                    None
                };
                let hz_0 = get_u32(&buf, &mut cursor)?;
                let hz_1 = get_i32(&buf, &mut cursor)?;
                let hz_2 = get_u32(&buf, &mut cursor)?;
                let hz = (hz_0, hz_1, hz_2);
                let build = get_u32(&buf, &mut cursor)?;
                let title = get_vec_u64(&buf, &mut cursor)?;
                let snap = if get_u8(&buf, &mut cursor)? != 0 {
                    Some(Box::new(get_snapshot(&buf, &mut cursor)?))
                } else {
                    None
                };
                result.push(Msg::Rec { t, cam, base, xs, cam8, hz, build, title, snap });
            }
            _ => return Err(Error::new(ErrorKind::InvalidData, "unknown message tag")),
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let tmpdir = std::env::temp_dir();
        let path = tmpdir.join("test_bbrec.bin");
        let mut writer = Writer::create(path.to_str().unwrap()).unwrap();

        let mut verts = Vec::new();
        verts.push(BbVert { x: 1.0, y: 2.0, z: 3.0, u: 4.0, v: 5.0, rgba: 0x12345678, obj: 99, local: 10, tag: 11, fl: 12 });
        verts.push(BbVert { x: 10.0, y: 20.0, z: 30.0, u: 40.0, v: 50.0, rgba: 0x87654321, obj: 100, local: 20, tag: 21, fl: 22 });

        let mut prims = Vec::new();
        prims.push(BbPrim { first: 100, state: 200, nverts: 50 });

        let mut states = Vec::new();
        states.push(BbState {
            caps: 1000, tex: 2000, bsrc: 3000, bdst: 4000, afunc: 5000, dfunc: 6000, shade: 7000, aref: 8000.0, ortho: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        });

        let snapshot = Box::new(Snapshot {
            t: 0.0,
            verts,
            prims,
            states,
            overflow: true,
            build: 10000,
            level_gen: 20000,
            cam8: Some([1, 2, 3, 4, 5, 6, 7, 8]),
            ply: [10.0, 20.0, 30.0],
            pu_d: [100.0, 200.0, 300.0],
            pu_parts: vec![1, 2, 3],
            variants: vec![1, 2, 3],
            fog_d: 1000.0,
            fcull: 2000.0,
            level: None,
            paused: true,
        });

        let msg = Msg::Rec {
            t: 1.0,
            cam: [1, 2, 3, 4, 5, 6],
            base: Some((10, 20)),
            xs: 30.0,
            cam8: Some([100, 200, 300, 400, 500, 600, 700, 800]),
            hz: (1000, 2000, 3000),
            build: 4000,
            title: vec![10000, 20000],
            snap: Some(snapshot),
        };

        writer.put(&msg).unwrap();
        writer.put(&Msg::Del(42)).unwrap();
        writer.put(&Msg::Tex {
            name: 100,
            w: 200,
            h: 300,
            rgba: vec![1, 2, 3, 4, 5, 6, 7, 8]
        }).unwrap();
        drop(writer);

        let msgs = read_all(path.to_str().unwrap()).unwrap();
        assert_eq!(msgs.len(), 3);

        match &msgs[0] {
            Msg::Rec { t, cam, base, xs, cam8, hz, build, title, snap } => {
                assert_eq!(*t, 1.0);
                assert_eq!(*cam, [1, 2, 3, 4, 5, 6]);
                assert_eq!(base, &Some((10, 20)));
                assert_eq!(*xs, 30.0);
                assert_eq!(cam8, &Some([100, 200, 300, 400, 500, 600, 700, 800]));
                assert_eq!(hz, &(1000, 2000, 3000));
                assert_eq!(*build, 4000);
                assert_eq!(title, &vec![10000, 20000]);
                let snap_ref = snap.as_ref().unwrap();
                assert_eq!(snap_ref.verts.len(), 2);
                assert_eq!(snap_ref.verts[0].x, 1.0);
                assert_eq!(snap_ref.verts[0].y, 2.0);
                assert_eq!(snap_ref.verts[0].z, 3.0);
                assert_eq!(snap_ref.verts[0].u, 4.0);
                assert_eq!(snap_ref.verts[0].v, 5.0);
                assert_eq!(snap_ref.verts[0].rgba, 0x12345678);
                assert_eq!(snap_ref.verts[0].obj, 99);
                assert_eq!(snap_ref.verts[0].local, 10);
                assert_eq!(snap_ref.verts[0].tag, 11);
                assert_eq!(snap_ref.verts[0].fl, 12);
                assert_eq!(snap_ref.verts[1].x, 10.0);
                assert_eq!(snap_ref.verts[1].y, 20.0);
                assert_eq!(snap_ref.verts[1].z, 30.0);
                assert_eq!(snap_ref.verts[1].u, 40.0);
                assert_eq!(snap_ref.verts[1].v, 50.0);
                assert_eq!(snap_ref.verts[1].rgba, 0x87654321);
                assert_eq!(snap_ref.verts[1].obj, 100);
                assert_eq!(snap_ref.verts[1].local, 20);
                assert_eq!(snap_ref.verts[1].tag, 21);
                assert_eq!(snap_ref.verts[1].fl, 22);
                assert_eq!(snap_ref.prims.len(), 1);
                assert_eq!(snap_ref.prims[0].first, 100);
                assert_eq!(snap_ref.prims[0].state, 200);
                assert_eq!(snap_ref.prims[0].nverts, 50);
                assert_eq!(snap_ref.states.len(), 1);
                assert_eq!(snap_ref.states[0].caps, 1000);
                assert_eq!(snap_ref.states[0].tex, 2000);
                assert_eq!(snap_ref.states[0].bsrc, 3000);
                assert_eq!(snap_ref.states[0].bdst, 4000);
                assert_eq!(snap_ref.states[0].afunc, 5000);
                assert_eq!(snap_ref.states[0].dfunc, 6000);
                assert_eq!(snap_ref.states[0].shade, 7000);
                assert_eq!(snap_ref.states[0].aref, 8000.0);
                assert_eq!(snap_ref.states[0].ortho, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
                assert_eq!(snap_ref.overflow, true);
                assert_eq!(snap_ref.build, 10000);
                assert_eq!(snap_ref.level_gen, 20000);
                assert_eq!(snap_ref.cam8, Some([1, 2, 3, 4, 5, 6, 7, 8]));
                assert_eq!(snap_ref.ply, [10.0, 20.0, 30.0]);
                assert_eq!(snap_ref.pu_d, [100.0, 200.0, 300.0]);
                assert_eq!(snap_ref.pu_parts, vec![1, 2, 3]);
                assert_eq!(snap_ref.variants, vec![1, 2, 3]);
                assert_eq!(snap_ref.fog_d, 1000.0);
                assert_eq!(snap_ref.fcull, 2000.0);
                assert_eq!(snap_ref.level, None);
                assert_eq!(snap_ref.paused, true);
            }
            _ => panic!("wrong message"),
        }

        match &msgs[1] {
            Msg::Del(id) => assert_eq!(*id, 42),
            _ => panic!("wrong message"),
        }

        match &msgs[2] {
            Msg::Tex { name, w, h, rgba } => {
                assert_eq!(*name, 100);
                assert_eq!(*w, 200);
                assert_eq!(*h, 300);
                assert_eq!(rgba, &[1, 2, 3, 4, 5, 6, 7, 8]);
            }
            _ => panic!("wrong message"),
        }

        std::fs::remove_file(path).unwrap();
    }
}
