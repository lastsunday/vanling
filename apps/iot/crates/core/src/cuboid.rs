//! Cuboid icon geometry: roll, pitch and yaw projected to a small icon box.
//! Kept host-testable so the footer only scales, fills and outlines the visible faces.

use core::f32::consts::PI;
use libm::{cosf, roundf, sinf, sqrtf};

/// Normalized coordinates span `-SCALE..=SCALE` inside the icon box.
pub const SCALE: i32 = 1_000;

const CAMERA_Z: f32 = 5.0;
/// A fixed three-quarter view so a level device still shows three faces.
const BASE_ROLL_DEG: f32 = -24.0;
const BASE_PITCH_DEG: f32 = -32.0;
/// Direction toward the light; only the ordering of face shades depends on it.
const LIGHT: [f32; 3] = [-0.45, -0.65, 0.61];

/// A projected vertex in normalized icon coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// Pairs of vertex indices forming the twelve cuboid edges.
pub const EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

const CORNERS: [[f32; 3]; 8] = [
    [-1.0, -0.65, -0.8],
    [1.0, -0.65, -0.8],
    [-1.0, 0.65, -0.8],
    [1.0, 0.65, -0.8],
    [-1.0, -0.65, 0.8],
    [1.0, -0.65, 0.8],
    [-1.0, 0.65, 0.8],
    [1.0, 0.65, 0.8],
];

/// The six quads' corner indices; outward orientation is resolved from the face centre.
const FACES: [[usize; 4]; 6] = [
    [0, 1, 3, 2],
    [4, 5, 7, 6],
    [0, 1, 5, 4],
    [2, 3, 7, 6],
    [0, 2, 6, 4],
    [1, 3, 7, 5],
];

/// One visible face with its four projected corners and shade bucket (`0` brightest).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Face {
    pub corners: [Point; 4],
    pub shade: u8,
}

impl Face {
    const EMPTY: Self = Self {
        corners: [Point { x: 0, y: 0 }; 4],
        shade: 0,
    };
}

/// Up to three visible faces, sorted brightest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Faces {
    faces: [Face; 3],
    len: usize,
}

impl Faces {
    pub fn as_slice(&self) -> &[Face] {
        &self.faces[..self.len]
    }
}

fn oriented(roll_deg_x10: i16, pitch_deg_x10: i16, yaw_deg_x10: i16) -> [[f32; 3]; 8] {
    let roll = (f32::from(roll_deg_x10) / 10.0 + BASE_ROLL_DEG) * PI / 180.0;
    let pitch = (f32::from(pitch_deg_x10) / 10.0 + BASE_PITCH_DEG) * PI / 180.0;
    let yaw = f32::from(yaw_deg_x10) / 10.0 * PI / 180.0;
    let (sr, cr) = (sinf(roll), cosf(roll));
    let (sp, cp) = (sinf(pitch), cosf(pitch));
    let (sy, cy) = (sinf(yaw), cosf(yaw));
    let mut points = [[0.0f32; 3]; 8];
    for (point, corner) in points.iter_mut().zip(CORNERS) {
        let [x, y, z] = corner;
        let (y, z) = (y * cr - z * sr, y * sr + z * cr);
        let (x, z) = (x * cp + z * sp, -x * sp + z * cp);
        let (x, y) = (x * cy - y * sy, x * sy + y * cy);
        *point = [x, y, z];
    }
    points
}

fn project([x, y, z]: [f32; 3]) -> Point {
    let depth = CAMERA_Z / (CAMERA_Z - z);
    let scale = 0.58 * SCALE as f32;
    Point {
        x: roundf(x * depth * scale) as i32,
        y: roundf(y * depth * scale) as i32,
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Builds the eight corners from `tilt_deg_x10` (`roll`, `pitch`, `yaw` in tenths).
pub fn cuboid(roll_deg_x10: i16, pitch_deg_x10: i16, yaw_deg_x10: i16) -> [Point; 8] {
    oriented(roll_deg_x10, pitch_deg_x10, yaw_deg_x10).map(project)
}

/// The visible faces for `tilt_deg_x10`, back-face culled and sorted brightest first.
pub fn faces(roll_deg_x10: i16, pitch_deg_x10: i16, yaw_deg_x10: i16) -> Faces {
    let raw = oriented(roll_deg_x10, pitch_deg_x10, yaw_deg_x10);
    let mut visible = [(f32::NEG_INFINITY, Face::EMPTY); 3];
    let mut len = 0;
    for ids in FACES {
        let (a, b, c, d) = (raw[ids[0]], raw[ids[1]], raw[ids[2]], raw[ids[3]]);
        let raw_normal = cross(sub(b, a), sub(c, a));
        let length = sqrtf(dot(raw_normal, raw_normal));
        if length <= 0.0 {
            continue;
        }
        let mut normal = [
            raw_normal[0] / length,
            raw_normal[1] / length,
            raw_normal[2] / length,
        ];
        let center = [
            (a[0] + b[0] + c[0] + d[0]) * 0.25,
            (a[1] + b[1] + c[1] + d[1]) * 0.25,
            (a[2] + b[2] + c[2] + d[2]) * 0.25,
        ];
        if dot(normal, center) < 0.0 {
            normal = [-normal[0], -normal[1], -normal[2]];
        }
        let view = [-center[0], -center[1], CAMERA_Z - center[2]];
        if dot(normal, view) <= 0.0 || len == visible.len() {
            continue;
        }
        let lit = dot(normal, LIGHT);
        let face = Face {
            corners: ids.map(|index| project(raw[index])),
            shade: 0,
        };
        let mut at = len;
        while at > 0 && visible[at - 1].0 < lit {
            visible[at] = visible[at - 1];
            at -= 1;
        }
        visible[at] = (lit, face);
        len += 1;
    }
    let mut out = [Face::EMPTY; 3];
    for (index, (_, face)) in visible.iter().enumerate().take(len) {
        let mut face = *face;
        face.shade = index as u8;
        out[index] = face;
    }
    Faces { faces: out, len }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tenths(deg: i16) -> i16 {
        deg * 10
    }

    #[test]
    fn level_keeps_the_box_inside_the_icon() {
        let points = cuboid(0, 0, 0);
        assert!(
            points
                .iter()
                .all(|p| p.x.abs() <= SCALE && p.y.abs() <= SCALE)
        );
        let left = points.iter().map(|p| p.x).min().unwrap();
        let right = points.iter().map(|p| p.x).max().unwrap();
        assert!(left < right);
    }

    #[test]
    fn each_axis_turns_the_projection() {
        let level = cuboid(0, 0, 0);
        assert_ne!(cuboid(tenths(35), 0, 0), level);
        assert_ne!(cuboid(0, tenths(35), 0), level);
        assert_ne!(cuboid(0, 0, tenths(35)), level);
    }

    #[test]
    fn every_orientation_stays_normalized() {
        for roll in (-180..=180).step_by(15) {
            for pitch in (-180..=180).step_by(15) {
                for yaw in (-180..=180).step_by(15) {
                    for point in cuboid(tenths(roll), tenths(pitch), tenths(yaw)) {
                        assert!(point.x.abs() <= SCALE, "{roll} {pitch} {yaw}: {point:?}");
                        assert!(point.y.abs() <= SCALE, "{roll} {pitch} {yaw}: {point:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_level_view_shows_three_distinctly_shaded_faces() {
        let view = faces(0, 0, 0);
        assert_eq!(view.as_slice().len(), 3);
        assert_eq!(
            view.as_slice()
                .iter()
                .map(|face| face.shade)
                .collect::<alloc::vec::Vec<_>>(),
            alloc::vec![0, 1, 2]
        );
    }

    #[test]
    fn every_orientation_culls_to_at_most_three_shaded_faces() {
        for roll in (-180..=180).step_by(30) {
            for pitch in (-180..=180).step_by(30) {
                for yaw in (-180..=180).step_by(30) {
                    let view = faces(tenths(roll), tenths(pitch), tenths(yaw));
                    let faces = view.as_slice();
                    assert!(!faces.is_empty() && faces.len() <= 3);
                    for (index, face) in faces.iter().enumerate() {
                        assert_eq!(usize::from(face.shade), index);
                        for point in face.corners {
                            assert!(point.x.abs() <= SCALE);
                            assert!(point.y.abs() <= SCALE);
                        }
                    }
                }
            }
        }
    }
}
