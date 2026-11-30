//! The game's camera per recorded frame and BBLIT-Remaster's exact reprojection (render.c hr_cam / reproject, M4e):
//! a vertex of the newest step without a partner gets its previous-step position from the two real cameras instead of
//! a fitted camera. Draft by the local model (modelqueue/hfr_cam.md), tests fixed in review.
pub fn reproject(a: &[u32; 8], b: &[u32; 8], x: f32, y: f32, z: f32) -> Option<[f64; 3]> {
    let view_b = to_view(x, y, z);
    let (c_b, c_b_inv, eye_b) = decode(b)?;
    let (c_a, c_a_inv, eye_a) = decode(a)?;
    
    let mut view_a = [0.0; 3];
    for i in 0..3 {
        view_a[i] = c_b_inv[i * 3] * view_b[0] + c_b_inv[i * 3 + 1] * view_b[1] + c_b_inv[i * 3 + 2] * view_b[2];
    }
    
    let mut world = [0.0; 3];
    for i in 0..3 {
        world[i] = view_a[i] + eye_b[i] - eye_a[i];
    }
    
    let mut view_result = [0.0; 3];
    for i in 0..3 {
        view_result[i] = c_a[i * 3] * world[0] + c_a[i * 3 + 1] * world[1] + c_a[i * 3 + 2] * world[2];
    }
    
    Some(view_result)
}

pub fn to_view(x: f32, y: f32, z: f32) -> [f64; 3] {
    let z = z as f64;
    let d = if z >= 0.0 { z + 1.0 } else { -z } / 400.0;
    [x as f64 * d, y as f64 * d, z]
}

pub fn decode(w: &[u32; 8]) -> Option<([f64; 9], [f64; 9], [f64; 3])> {
    let mut c = [0.0; 9];
    for i in 0..9 {
        let word_idx = i / 2;
        let half_idx = i % 2;
        let val = (w[word_idx] >> (16 * half_idx)) as u16 as i16;
        c[i] = val as f64 / 4096.0;
    }
    
    let mut eye = [0.0; 3];
    for i in 0..3 {
        eye[i] = -(w[5 + i] as i32) as f64;
    }
    
    let mut c_inv = [0.0; 9];
    let det = c[0] * (c[4] * c[8] - c[5] * c[7]) - c[1] * (c[3] * c[8] - c[5] * c[6]) + c[2] * (c[3] * c[7] - c[4] * c[6]);
    
    if det.abs() < 1e-9 {
        return None;
    }
    
    let det_inv = 1.0 / det;
    
    c_inv[0] = (c[4] * c[8] - c[5] * c[7]) * det_inv;
    c_inv[1] = (c[2] * c[7] - c[1] * c[8]) * det_inv;
    c_inv[2] = (c[1] * c[5] - c[2] * c[4]) * det_inv;
    c_inv[3] = (c[5] * c[6] - c[3] * c[8]) * det_inv;
    c_inv[4] = (c[0] * c[8] - c[2] * c[6]) * det_inv;
    c_inv[5] = (c[2] * c[3] - c[0] * c[5]) * det_inv;
    c_inv[6] = (c[3] * c[7] - c[4] * c[6]) * det_inv;
    c_inv[7] = (c[1] * c[6] - c[0] * c[7]) * det_inv;
    c_inv[8] = (c[0] * c[4] - c[1] * c[3]) * det_inv;
    
    Some((c, c_inv, eye))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_camera(c: [[i16; 3]; 3], eye: [i32; 3]) -> [u32; 8] {
        let mut result = [0u32; 8];
        for i in 0..3 {
            for j in 0..3 {
                let val = c[i][j];
                let word_idx = (i * 3 + j) / 2;
                let half_idx = (i * 3 + j) % 2;
                result[word_idx] |= (val as u16 as u32) << (16 * half_idx);
            }
        }
        for i in 0..3 {
            result[5 + i] = (-eye[i]) as u32;   // the words hold -eye
        }
        result
    }

    #[test]
    fn test_identity() {
        let identity = build_camera([[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]], [0, 0, 0]);
        let x = 10.0;
        let y = 20.0;
        let z = -500.0;
        let result = reproject(&identity, &identity, x, y, z).unwrap();
        let expected = to_view(x, y, z);
        assert!(result.iter().zip(expected.iter()).all(|(a, b)| (a - b).abs() < 1e-6));
    }

    #[test]
    fn test_eye_shift() {
        let eye_a = [0, 0, 0];
        let eye_b = [100, 0, 0];
        let cam_a = build_camera([[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]], eye_a);
        let cam_b = build_camera([[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]], eye_b);
        // screen (8, 16) at z -500 is view (10, 20, -500)
        let (x, y, z) = (8.0, 16.0, -500.0);
        let result = reproject(&cam_a, &cam_b, x, y, z).unwrap();
        assert!((result[0] - 110.0).abs() < 1e-6);
        assert!((result[1] - 20.0).abs() < 1e-6);
        assert!((result[2] - (-500.0)).abs() < 1e-6);
    }
}
