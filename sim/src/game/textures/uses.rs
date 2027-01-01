//! What the textures of a level are used for: every model is searched for the looks of its faces as it is read, so that later only those
//! textures are made that somebody needs.
use super::super::object::view;
use super::{Look, Texture, SHARES};
use crate::mem::Mem;

view! {
    /// A mesh, as far as it is needed here: its faces, rows of faces of one kind each.
    Mesh {
        faces, set_faces: u32 at 0x10;
        face_count, set_face_count: i32 at 0x14;
    }
}

/// A model in the level's data: the number of its meshes, then the meshes themselves.
const MESH_COUNT: u32 = 0x08;
const MESHES: u32 = 0x0c;
const MESH_SIZE: u32 = 0x1c;

/// Every row begins with the number of its faces and has its kind here; the faces themselves begin there, too, and leave the place free.
const KIND: u32 = 3;
/// The kind of the faces of a thing that is a flat picture.
const FLAT: u8 = 0x64;

/// What the faces of a kind tell about textures: where in a face the number of the texture is and, if it can be mixed, where the look is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Told {
    Nothing,
    /// a texture that is always solid
    Solid { texture: u32 },
    Mixed { texture: u32, look: u32 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Row {
    /// a face for itself, with its size
    Single(u32),
    /// one thing with a list of places behind it, 12 bytes each
    List,
    /// faces of one kind and their size
    Faces(u32, Told),
}

fn row(kind: u8) -> Option<Row> {
    const IN_PART: Told = Told::Mixed { texture: 6, look: 10 };
    Some(match kind {
        0x00 | 0x04 => Row::Single(0x10),
        0x08 | 0x0c => Row::Single(0x38),
        0x10 => Row::Single(0x14),
        0x44 => Row::List,
        0x14 => Row::Faces(0x10, Told::Nothing),
        0x18 | 0x24 => Row::Faces(0x14, Told::Nothing),
        0x28 | 0x48 => Row::Faces(0x18, Told::Nothing),
        0x4c => Row::Faces(0x1c, Told::Nothing),
        0x1c | 0x34 => Row::Faces(0x18, IN_PART),
        0x20 | 0x38 => Row::Faces(0x1c, IN_PART),
        0x2c | 0x3c => Row::Faces(0x20, IN_PART),
        0x30 => Row::Faces(0x24, IN_PART),
        0x40 => Row::Faces(0x28, IN_PART),
        0x4a => Row::Faces(0x1c, Told::Solid { texture: 4 }),
        0x4e => Row::Faces(0x20, Told::Solid { texture: 4 }),
        FLAT => Row::Faces(0x10, Told::Mixed { texture: 10, look: 6 }),
        _ => return None,
    })
}

/// Notes the uses of all textures of a model. An unknown kind of face ends the search, for the meshes behind it, too.
pub fn note(m: &mut Mem, model: u32) {
    for k in 0..m.u32(model + MESH_COUNT) {
        if note_mesh(m, Mesh(model + MESHES + MESH_SIZE * k)).is_none() {
            return;
        }
    }
}

fn note_mesh(m: &mut Mem, mesh: Mesh) -> Option<()> {
    let mut at = mesh.faces(m);
    let mut left = mesh.face_count(m);
    while left != 0 {
        let count = m.u16(at) as u32;
        match row(m.u8(at + KIND))? {
            Row::Single(size) => {
                at += size;
                left -= 1;
            }
            Row::List => {
                at += 4 + 12 * count;
                left -= 1;
            }
            Row::Faces(size, told) => {
                for k in 0..count {
                    note_face(m, at + size * k, told);
                }
                at += size * count;
                left -= count as i32;
            }
        }
    }
    Some(())
}

fn note_face(m: &mut Mem, face: u32, told: Told) {
    match told {
        Told::Nothing => {}
        // All that was known about the texture before is forgotten here, its other looks, too.
        Told::Solid { texture } => Texture::numbered(m.u16(face + texture) as u32).set_uses(m, Look::Solid.bit()),
        Told::Mixed { texture, look } => {
            const FLAGS: u32 = 2;
            const IS_MIXED: u16 = 8;
            let is_mixed = m.u16(face + FLAGS) & IS_MIXED != 0;
            let look = if is_mixed { Look::ALL[(m.u8(face + look) >> 5 & 3) as usize] } else { Look::Solid };
            let texture = Texture::numbered(m.u16(face + texture) as u32);
            let uses = texture.uses(m) | look.bit();
            texture.set_uses(m, uses);
        }
    }
}

/// A flat thing whose picture changes: the mesh names one texture, but the pictures come from a sheet that begins with texture `sheet`. The uses
/// of the sheet count for the texture of the mesh, too. The textures that share uses form a chain, each names the next.
pub fn share(m: &mut Mem, mesh: u32, sheet: u32) {
    const TEXTURE: u32 = 10;
    const FACE_SIZE: u32 = 0x10;
    if mesh == 0 {
        return;
    }
    let mut at = Mesh(mesh).faces(m);
    let mut left = Mesh(mesh).face_count(m);
    while left != 0 && m.u8(at + KIND) == FLAT {
        let count = m.u16(at) as u32;
        for _ in 0..count {
            let first = Texture::numbered(m.u16(at + TEXTURE) as u32);
            let mut last = first;
            loop {
                let next = last.look(m);
                if next == 0 || next as u32 == sheet {
                    break;
                }
                last = Texture::numbered(next as u32);
            }
            last.set_look(m, sheet as i16);
            let uses = first.uses(m) | SHARES;
            first.set_uses(m, uses);
            at += FACE_SIZE;
            left -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: u32 = 0x1000;
    const FACES: u32 = 0x1100;

    fn memory() -> Mem {
        let mut m = Mem::default();
        m.add(MODEL, vec![0; 0x1000]);
        m.add(0x52f000, vec![0; 0x19000]);
        m.set_u32(MODEL + MESH_COUNT, 1);
        m.set_u32(MODEL + MESHES + 0x10, FACES);
        m
    }

    /// A row of faces with a texture each.
    fn faces(m: &mut Mem, at: u32, kind: u8, size: u32, textures: &[(u16, u8)]) {
        for (k, (texture, look)) in (0..).zip(textures) {
            m.set_u16(at + size * k, if k == 0 { textures.len() as u16 } else { 0 });
            m.set_u8(at + size * k + 3, kind);
            m.set_u8(at + size * k + 2, 8);
            m.set_u16(at + size * k + 6, *texture);
            m.set_u8(at + size * k + 10, look << 5);
        }
    }

    #[test]
    fn looks_are_collected() {
        let mut m = memory();
        faces(&mut m, FACES, 0x34, 0x18, &[(5, 0), (5, 2), (6, 3)]);
        m.set_i32(MODEL + MESHES + 0x14, 3);
        note(&mut m, MODEL);
        assert_eq!([5, 6, 7].map(|n| Texture::numbered(n).uses(&m)), [0b101, 0b1000, 0]);
        // a solid face over the whole texture wipes them out
        m.set_u8(FACES + 3, 0x4a);
        m.set_u16(FACES, 1);
        m.set_u16(FACES + 4, 5);
        m.set_i32(MODEL + MESHES + 0x14, 1);
        note(&mut m, MODEL);
        assert_eq!(Texture::numbered(5).uses(&m), Look::Solid.bit());
    }

    #[test]
    fn chain_of_shared_uses() {
        let mut m = memory();
        faces(&mut m, FACES, FLAT, 0x10, &[(0, 0)]);
        m.set_u16(FACES + 10, 9);
        let mesh = MODEL + MESHES;
        m.set_i32(mesh + 0x14, 1);
        for sheet in [20, 30, 20] {
            share(&mut m, mesh, sheet);
        }
        assert_eq!([9, 20, 30].map(|n| Texture::numbered(n).look(&m)), [20, 30, 0]);
        assert_eq!(Texture::numbered(9).uses(&m), SHARES);
    }
}
