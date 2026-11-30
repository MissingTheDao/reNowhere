use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Verts {
    Pc(Vec<([f32; 3], u32)>),
    Ps1(Vec<([i16; 3], u16)>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prim {
    pub kind: u8,
    pub flags: u8,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TmdObject {
    pub verts: Verts,
    pub prims: Vec<Prim>,
    pub prim_end: usize,
    pub vert_top: u32,
    pub normal_top: u32,
    pub n_prim: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TmdError {
    NotTmd(usize),
    UnknownPrim { kind: u8, at: usize },
    Truncated,
}

impl fmt::Display for TmdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TmdError::NotTmd(off) => write!(f, "Not a TMD at offset {}", off),
            TmdError::UnknownPrim { kind, at } => write!(f, "Unknown primitive kind 0x{:02x} at {}", kind, at),
            TmdError::Truncated => write!(f, "Truncated data"),
        }
    }
}

/// (bytes per primitive, grouped) per type, exactly the reference PRIM table; 0x44 handled separately.
pub fn prim_layout(kind: u8) -> Option<(usize, bool)> {
    match kind {
        0x00 => Some((16, false)),
        0x04 => Some((16, false)),
        0x08 => Some((56, false)),
        0x0c => Some((56, false)),
        0x10 => Some((20, false)),
        0x14 => Some((16, true)),
        0x18 => Some((20, true)),
        0x1c => Some((24, true)),
        0x20 => Some((28, true)),
        0x24 => Some((20, true)),
        0x28 => Some((24, true)),
        0x48 => Some((24, true)),
        0x2c => Some((32, true)),
        0x30 => Some((36, true)),
        0x34 => Some((24, true)),
        0x38 => Some((28, true)),
        0x3c => Some((32, true)),
        0x40 => Some((40, true)),
        0x4a => Some((28, true)),
        0x4c => Some((28, true)),
        0x4e => Some((32, true)),
        0x64 => Some((16, true)),
        _ => None,
    }
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 <= b.len() {
        Some(u32::from_le_bytes(b[off..off + 4].try_into().ok()?))
    } else {
        None
    }
}

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 <= b.len() {
        Some(u16::from_le_bytes(b[off..off + 2].try_into().ok()?))
    } else {
        None
    }
}

fn read_f32(b: &[u8], off: usize) -> Option<f32> {
    if off + 4 <= b.len() {
        Some(f32::from_le_bytes(b[off..off + 4].try_into().ok()?))
    } else {
        None
    }
}

fn read_i16(b: &[u8], off: usize) -> Option<i16> {
    if off + 2 <= b.len() {
        Some(i16::from_le_bytes(b[off..off + 2].try_into().ok()?))
    } else {
        None
    }
}

/// Header at off: u32 id 0x41, u32 flags, u32 nobj; object table at off+12, 7 x u32 each {vert_top, n_vert,
/// normal_top, n_normal, prim_top, n_prim, scale}; tops relative to off+12. PC vertex 16 B {f32 x,y,z, u32 slot};
/// PS1 vertex 8 B {i16 x,y,z, u16 slot}. Primitives: 4-byte header {u16 count, u8 flags, u8 kind}; kind 0x44 = one
/// primitive of count*12+4 bytes on PC, count*8+4 on PS1; grouped kinds carry `count` primitives of that size (counting towards n_prim);
/// others one primitive. Note the reference also keeps the vertex u32/u16 (`index`) - include it.
pub fn parse(b: &[u8], off: usize, pc: bool) -> Result<Vec<TmdObject>, TmdError> {
    let ident = read_u32_le(b, off).ok_or(TmdError::Truncated)?;
    if ident != 0x41 {
        return Err(TmdError::NotTmd(off));
    }
    let _flags = read_u32_le(b, off + 4).ok_or(TmdError::Truncated)?;
    let nobj = read_u32_le(b, off + 8).ok_or(TmdError::Truncated)?;

    let base = off + 12;
    let mut objs = Vec::with_capacity(nobj as usize);

    for k in 0..nobj {
        let obj_off = base + 28 * k as usize;
        let vt = read_u32_le(b, obj_off).ok_or(TmdError::Truncated)?;
        let nv = read_u32_le(b, obj_off + 4).ok_or(TmdError::Truncated)?;
        let _nt = read_u32_le(b, obj_off + 8).ok_or(TmdError::Truncated)?;
        let _nn = read_u32_le(b, obj_off + 12).ok_or(TmdError::Truncated)?;
        let pt = read_u32_le(b, obj_off + 16).ok_or(TmdError::Truncated)?;
        let np_ = read_u32_le(b, obj_off + 20).ok_or(TmdError::Truncated)?;
        let _sc = read_u32_le(b, obj_off + 24).ok_or(TmdError::Truncated)?;

        let mut verts_pc: Vec<([f32; 3], u32)> = Vec::new(); // review fix: one list per layout
        let mut verts_ps1: Vec<([i16; 3], u16)> = Vec::new();
        for i in 0..nv {
            let v_off = base + vt as usize + if pc { 16 * i as usize } else { 8 * i as usize };
            if pc {
                let x = read_f32(b, v_off).ok_or(TmdError::Truncated)?;
                let y = read_f32(b, v_off + 4).ok_or(TmdError::Truncated)?;
                let z = read_f32(b, v_off + 8).ok_or(TmdError::Truncated)?;
                let idx = read_u32_le(b, v_off + 12).ok_or(TmdError::Truncated)?;
                verts_pc.push(([x, y, z], idx));
            } else {
                let x = read_i16(b, v_off).ok_or(TmdError::Truncated)?;
                let y = read_i16(b, v_off + 2).ok_or(TmdError::Truncated)?;
                let z = read_i16(b, v_off + 4).ok_or(TmdError::Truncated)?;
                let idx = read_u16_le(b, v_off + 6).ok_or(TmdError::Truncated)?;
                verts_ps1.push(([x, y, z], idx));
            }
        }

        let mut prims = Vec::new();
        let mut p = base + pt as usize;
        let mut left = np_;

        while left > 0 {
            let cnt = read_u16_le(b, p).ok_or(TmdError::Truncated)?;
            let fl = b.get(p + 2).ok_or(TmdError::Truncated)?;
            let typ = b.get(p + 3).ok_or(TmdError::Truncated)?;

            if *typ == 0x44 {
                // one primitive of count * 12 + 4 bytes on PC (f32 xyz), count * 8 + 4 on PS1 (i16 xyz + pad);
                // the PS1 size found 2026-11-17 by a size search over every PS1 model (hand-written fix, 1 line)
                let size = (cnt as usize) * if pc { 12 } else { 8 } + 4;
                let prim_bytes = b.get(p..p + size).ok_or(TmdError::Truncated)?.to_vec(); // review fix: header included, as the reference
                prims.push(Prim {
                    kind: *typ,
                    flags: *fl,
                    bytes: prim_bytes,
                });
                p += size;
                left -= 1;
                continue;
            }

            let layout = prim_layout(*typ).ok_or(TmdError::UnknownPrim { kind: *typ, at: p })?;
            let size = layout.0;
            let grouped = layout.1;
            let n = if grouped { cnt as usize } else { 1 };

            for j in 0..n {
                let start = p + j * size;
                let end = start + size;
                let prim_bytes = b.get(start..end).ok_or(TmdError::Truncated)?.to_vec();
                prims.push(Prim {
                    kind: *typ,
                    flags: *fl,
                    bytes: prim_bytes,
                });
            }

            p += n * size;
            left = left.saturating_sub(n as u32); // review fix: the reference lets it go negative to end the loop
        }

        let prim_end = p - base;

        objs.push(TmdObject {
            verts: if pc { Verts::Pc(verts_pc) } else { Verts::Ps1(verts_ps1) },
            prims,
            prim_end,
            vert_top: vt,
            normal_top: _nt,
            n_prim: np_,
        });
    }

    Ok(objs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_test_tmd(pc: bool) -> Vec<u8> {
        // Header: id=0x41, flags=0, nobj=1
        let mut buf: Vec<u8> = vec![0x41, 0x00, 0x00, 0x00, // id
                                     0x00, 0x00, 0x00, 0x00, // flags
                                     0x01, 0x00, 0x00, 0x00]; // nobj

        // Object table (7 u32s) at offset 12
        // vert_top=28, n_vert=2, normal_top=0, n_normal=0, prim_top=60, n_prim=2, scale=0
        let obj_base = 12;
        let obj_off = obj_base + 28 * 0;
        buf.extend_from_slice(&28u32.to_le_bytes()); // vert_top
        buf.extend_from_slice(&2u32.to_le_bytes());  // n_vert
        buf.extend_from_slice(&0u32.to_le_bytes());  // normal_top
        buf.extend_from_slice(&0u32.to_le_bytes());  // n_normal
        buf.extend_from_slice(&60u32.to_le_bytes()); // prim_top
        buf.extend_from_slice(&2u32.to_le_bytes());  // n_prim
        buf.extend_from_slice(&0u32.to_le_bytes());  // scale

        // Vertices at 12 + 28 = 40
        // PC: 2 verts, 16 bytes each
        if pc {
            // Vert 0: x=0, y=0, z=0, idx=0
            buf.extend_from_slice(&0.0f32.to_le_bytes());
            buf.extend_from_slice(&0.0f32.to_le_bytes());
            buf.extend_from_slice(&0.0f32.to_le_bytes());
            buf.extend_from_slice(&0u32.to_le_bytes());
            // Vert 1: x=1, y=1, z=1, idx=1
            buf.extend_from_slice(&1.0f32.to_le_bytes());
            buf.extend_from_slice(&1.0f32.to_le_bytes());
            buf.extend_from_slice(&1.0f32.to_le_bytes());
            buf.extend_from_slice(&1u32.to_le_bytes());
        } else {
            // PS1: 2 verts, 8 bytes each
            buf.extend_from_slice(&0i16.to_le_bytes());
            buf.extend_from_slice(&0i16.to_le_bytes());
            buf.extend_from_slice(&0i16.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&1i16.to_le_bytes());
            buf.extend_from_slice(&1i16.to_le_bytes());
            buf.extend_from_slice(&1i16.to_le_bytes());
            buf.extend_from_slice(&1u16.to_le_bytes());
            buf.extend_from_slice(&[0u8; 16]); // review fix: pad to the primitive start at 12 + 60 = 72
        }

        // Primitives at 12 + 60 = 72
        // Prim 1: kind 0x00, count 1, flags 0. Size 16.
        // Header: count=1, flags=0, kind=0x00
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.push(0x00); // flags
        buf.push(0x00); // kind
        // review fix: 16 bytes per primitive including the 4-byte header
        buf.extend_from_slice(&[0u8; 12]);

        // Prim 2: kind 0x44, count 1, flags 0. Size 1*12+4 = 16.
        // Header: count=1, flags=0, kind=0x44
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.push(0x00); // flags
        buf.push(0x44); // kind
        // review fix: 16 bytes per primitive including the 4-byte header
        buf.extend_from_slice(&[0u8; 12]);

        buf
    }

    #[test]
    fn test_parse_pc_tmd() {
        let b = build_test_tmd(true);
        let objs = parse(&b, 0, true).unwrap();
        assert_eq!(objs.len(), 1);
        let obj = &objs[0];
        assert_eq!(obj.verts, Verts::Pc(vec!{([0.0, 0.0, 0.0], 0), ([1.0, 1.0, 1.0], 1)}));
        assert_eq!(obj.prims.len(), 2);
        assert_eq!(obj.prims[0].kind, 0x00);
        assert_eq!(obj.prims[0].bytes.len(), 16);
        assert_eq!(obj.prims[1].kind, 0x44);
        assert_eq!(obj.prims[1].bytes.len(), 16);
        // prim_end = 60 + 32 = 92. base=12. p=92. prim_end = 92 - 12 = 80?
        // Wait, let's trace:
        // off=0. base=12.
        // pt=60. p = 12 + 60 = 72.
        // Prim 1: size 16. p becomes 72 + 16 = 88.
        // Prim 2: size 16. p becomes 88 + 16 = 104.
        // prim_end = 104 - 12 = 92.
        assert_eq!(obj.prim_end, 92);
    }

    #[test]
    fn test_parse_ps1_tmd() {
        let b = build_test_tmd(false);
        let objs = parse(&b, 0, false).unwrap();
        assert_eq!(objs.len(), 1);
        let obj = &objs[0];
        assert_eq!(obj.verts, Verts::Ps1(vec!{([0, 0, 0], 0), ([1, 1, 1], 1)}));
        // PS1: the 0x44 primitive (count 1) is 1 * 8 + 4 = 12 bytes: 72 + 16 + 12 - 12 = 88 (hand-computed)
        assert_eq!(obj.prim_end, 88);
    }

    #[test]
    fn test_parse_unknown_prim() {
        let mut b = build_test_tmd(true);
        // Change second prim kind to 0x02
        // review fix: second prim header at 72 + 16 = 88, kind byte at 91
        b[91] = 0x02;
        let result = parse(&b, 0, true);
        assert!(result.is_err());
        match result {
            Err(TmdError::UnknownPrim { kind, at }) => {
                assert_eq!(kind, 0x02);
                assert_eq!(at, 88);
            }
            _ => panic!("Expected UnknownPrim error"),
        }
    }

    #[test]
    fn test_parse_not_tmd() {
        let b = vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00];
        let result = parse(&b, 0, true);
        assert!(result.is_err());
        match result {
            Err(TmdError::NotTmd(off)) => assert_eq!(off, 0),
            _ => panic!("Expected NotTmd error"),
        }
    }

    #[test]
    fn test_parse_truncated() {
        let b = vec![0x41, 0x00, 0x00, 0x00];
        let result = parse(&b, 0, true);
        assert!(result.is_err());
        match result {
            Err(TmdError::Truncated) => {},
            _ => panic!("Expected Truncated error"),
        }
    }
}

// ---- mesh assembly (Q06, model-drafted) ----

#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub kind: u8,
    pub flags: u8,
    pub v: Vec<usize>,
    pub uv: Option<Vec<u8>>,
    pub rgb: Vec<[u8; 3]>,
    pub tex: Option<u16>,
}

/// Byte offsets per kind (idx, uv, rgb, tex, tsb) exactly as GEOM in the reference; None for other kinds.
#[derive(Debug, Clone, PartialEq)]
pub struct Geom {
    pub idx: &'static [usize],
    pub uv: Option<&'static [usize]>,
    pub rgb: &'static [usize],
    pub tex: Option<usize>,
    pub tsb: Option<usize>,
}

pub fn geom(kind: u8) -> Option<Geom> {
    match kind {
        0x34 => Some(Geom {
            idx: &[20, 22, 14],
            uv: Some(&[4, 5, 8, 9, 12, 13]),
            rgb: &[16],
            tex: Some(6),
            tsb: Some(10),
        }),
        0x38 => Some(Geom {
            idx: &[20, 22, 24, 26],
            uv: Some(&[4, 5, 8, 9, 12, 13, 14, 15]),
            rgb: &[16],
            tex: Some(6),
            tsb: Some(10),
        }),
        0x3c => Some(Geom {
            idx: &[28, 30, 14],
            uv: Some(&[4, 5, 8, 9, 12, 13]),
            rgb: &[16, 20, 24],
            tex: Some(6),
            tsb: Some(10),
        }),
        0x40 => Some(Geom {
            idx: &[32, 34, 36, 38],
            uv: Some(&[4, 5, 8, 9, 12, 13, 14, 15]),
            rgb: &[16, 20, 24, 28],
            tex: Some(6),
            tsb: Some(10),
        }),
        0x48 => Some(Geom {
            idx: &[16, 18, 20],
            uv: None,
            rgb: &[4, 8, 12],
            tex: None,
            tsb: None,
        }),
        0x4a => Some(Geom {
            idx: &[20, 22, 24],
            uv: None,
            rgb: &[8, 12, 16],
            tex: Some(4),
            tsb: Some(6),
        }),
        0x4c => Some(Geom {
            idx: &[20, 22, 24, 26],
            uv: None,
            rgb: &[4, 8, 12, 16],
            tex: None,
            tsb: None,
        }),
        0x4e => Some(Geom {
            idx: &[24, 26, 28, 30],
            uv: None,
            rgb: &[8, 12, 16, 20],
            tex: Some(4),
            tsb: Some(6),
        }),
        _ => None,
    }
}

/// PC objects only (Verts::Pc; Ps1 objects contribute their vertices converted to f32 and no special handling).
/// Vertices concatenated over objects; index base = start of the object's vertices; a 0x44 primitive appends its
/// `count` f32 x/y/z vertices (from byte 4, 12 bytes each) and moves the base to them; faces only for kinds with a Geom;
/// indices u16 LE at the idx offsets + base; uv = bytes at uv offsets; rgb = 3 bytes at each rgb offset; tex = u16 at tex.
pub fn mesh(objs: &[TmdObject]) -> (Vec<[f32; 3]>, Vec<Face>) {
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut faces: Vec<Face> = Vec::new();

    for obj in objs {
        // Convert vertices to f32 if Ps1, otherwise use Pc directly
        let obj_verts: Vec<[f32; 3]> = match &obj.verts {
            Verts::Pc(v) => v.iter().map(|(pos, _)| *pos).collect(),
            Verts::Ps1(v) => v.iter().map(|(pos, _)| [pos[0] as f32, pos[1] as f32, pos[2] as f32]).collect(),
        };
        
        let start_base = vertices.len();
        vertices.extend(obj_verts);
        
        let mut current_base = start_base;

        for prim in &obj.prims {
            if prim.kind == 0x44 {
                // 0x44 primitive: count u16 at offset 0, then count * 12 bytes of f32 xyz
                if prim.bytes.len() < 4 {
                    continue;
                }
                let count = u16::from_le_bytes(prim.bytes[0..2].try_into().unwrap()) as usize;
                current_base = vertices.len(); // review fix: the base is the start of the new block (reference: base = len(V), then append)
                // Each vertex is 12 bytes (3 f32s)
                let data_start = 4;
                for i in 0..count {
                    let offset = data_start + i * 12;
                    if offset + 12 > prim.bytes.len() {
                        break;
                    }
                    let chunk = &prim.bytes[offset..offset + 12];
                    let x = f32::from_le_bytes(chunk[0..4].try_into().unwrap());
                    let y = f32::from_le_bytes(chunk[4..8].try_into().unwrap());
                    let z = f32::from_le_bytes(chunk[8..12].try_into().unwrap());
                    vertices.push([x, y, z]);
                }
                continue;
            }

            let g = match geom(prim.kind) {
                Some(g) => g,
                None => continue,
            };

            let mut v_indices = Vec::with_capacity(g.idx.len());
            for &offset in g.idx {
                if offset + 2 > prim.bytes.len() {
                    continue;
                }
                let idx = u16::from_le_bytes(prim.bytes[offset..offset + 2].try_into().unwrap()) as usize;
                v_indices.push(current_base + idx);
            }

            let mut uv_bytes = Vec::new();
            if let Some(uv_offsets) = g.uv {
                for &offset in uv_offsets {
                    if offset < prim.bytes.len() {
                        uv_bytes.push(prim.bytes[offset]);
                    }
                }
            }

            let mut rgb_colors = Vec::new();
            for &offset in g.rgb {
                if offset + 3 <= prim.bytes.len() {
                    rgb_colors.push([prim.bytes[offset], prim.bytes[offset + 1], prim.bytes[offset + 2]]);
                }
            }

            let tex = if let Some(tex_offset) = g.tex {
                if tex_offset + 2 <= prim.bytes.len() {
                    Some(u16::from_le_bytes(prim.bytes[tex_offset..tex_offset + 2].try_into().unwrap()))
                } else {
                    None
                }
            } else {
                None
            };

            faces.push(Face {
                kind: prim.kind,
                flags: prim.flags,
                v: v_indices,
                uv: if uv_bytes.is_empty() { None } else { Some(uv_bytes) },
                rgb: rgb_colors,
                tex,
            });
        }
    }

    (vertices, faces)
}

#[cfg(test)]
mod mesh_tests {
    use super::*;

    #[test]
    fn test_mesh_basic() {
        // One object with 4 vertices and one kind-0x40 primitive (40 bytes, indices 0,1,2,3 at offsets 32..39) ->
        // 1 face v [0,1,2,3]; then a 0x44 with 2 vertices followed by a 0x48 using indices 0,1,0 -> its v = [4,5,4].
        
        let verts = Verts::Pc(vec![
            ([0.0, 0.0, 0.0], 0),
            ([1.0, 0.0, 0.0], 1),
            ([1.0, 1.0, 0.0], 2),
            ([0.0, 1.0, 0.0], 3),
        ]);

        // Build 0x40 primitive bytes (40 bytes total)
        // Offsets 32,34,36,38 for indices
        let mut prim_40_bytes = vec![0u8; 40];
        // Indices 0,1,2,3 at 32,34,36,38
        prim_40_bytes[32..34].copy_from_slice(&0u16.to_le_bytes());
        prim_40_bytes[34..36].copy_from_slice(&1u16.to_le_bytes());
        prim_40_bytes[36..38].copy_from_slice(&2u16.to_le_bytes());
        prim_40_bytes[38..40].copy_from_slice(&3u16.to_le_bytes());
        
        // Build 0x44 primitive bytes
        // Count=2 at offset 0, then 2*12=24 bytes of vertices
        let mut prim_44_bytes = vec![0u8; 4 + 24];
        prim_44_bytes[0..2].copy_from_slice(&2u16.to_le_bytes());
        // Vertex 0
        prim_44_bytes[4..8].copy_from_slice(&10.0f32.to_le_bytes());
        prim_44_bytes[8..12].copy_from_slice(&10.0f32.to_le_bytes());
        prim_44_bytes[12..16].copy_from_slice(&10.0f32.to_le_bytes());
        // Vertex 1
        prim_44_bytes[16..20].copy_from_slice(&20.0f32.to_le_bytes());
        prim_44_bytes[20..24].copy_from_slice(&20.0f32.to_le_bytes());
        prim_44_bytes[24..28].copy_from_slice(&20.0f32.to_le_bytes());

        // Build 0x48 primitive (24 bytes)
        // Offsets 16,18,20 for indices
        let mut prim_48_bytes = vec![0u8; 24];
        prim_48_bytes[16..18].copy_from_slice(&0u16.to_le_bytes());
        prim_48_bytes[18..20].copy_from_slice(&1u16.to_le_bytes());
        prim_48_bytes[20..22].copy_from_slice(&0u16.to_le_bytes());

        let obj = TmdObject {
            verts,
            prims: vec![
                Prim { kind: 0x40, flags: 0, bytes: prim_40_bytes },
                Prim { kind: 0x44, flags: 0, bytes: prim_44_bytes },
                Prim { kind: 0x48, flags: 0, bytes: prim_48_bytes },
            ],
            prim_end: 0,
            vert_top: 0,
            normal_top: 0,
            n_prim: 3,
        };

        let (vertices, faces) = mesh(&[obj]);

        // First 4 vertices are from object
        assert_eq!(vertices.len(), 6); // 4 + 2 from 0x44
        assert_eq!(faces.len(), 2);

        // First face from 0x40
        assert_eq!(faces[0].kind, 0x40);
        assert_eq!(faces[0].v, vec![0, 1, 2, 3]);

        // Second face from 0x48
        // After 0x44, base moved to index 4. Indices 0,1,0 become 4,5,4
        assert_eq!(faces[1].kind, 0x48);
        assert_eq!(faces[1].v, vec![4, 5, 4]);
    }
}
