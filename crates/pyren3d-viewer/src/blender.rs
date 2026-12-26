//! Static parts baked by the Blender tools in tools/. All data is embedded at build
//! time. Decode directly into the existing building or skinned vertex buffer.
use glam::Vec3;

pub const PORCH: &[u8] = include_bytes!("blender/porch.mesh");
pub const WINDOW_FRAME: &[u8] = include_bytes!("blender/window.mesh");
pub const BENCH: &[u8] = include_bytes!("blender/bench.mesh");
pub const GARDEN: &[u8] = include_bytes!("blender/garden.mesh");
pub const PACK: &[u8] = include_bytes!("blender/pack.mesh");

pub const PORTRAIT: &[u8] = include_bytes!("blender/portrait.mesh");
pub const EYES: &[u8] = include_bytes!("blender/eyes.mesh");
pub const BROWS: &[u8] = include_bytes!("blender/brows.mesh");
pub const LIPS: &[u8] = include_bytes!("blender/lips.mesh");
pub const SHOE: &[u8] = include_bytes!("blender/shoe.mesh");
pub const CAP: &[u8] = include_bytes!("blender/cap.mesh");
pub const SHADES: &[u8] = include_bytes!("blender/shades.mesh");
pub const WATCH: &[u8] = include_bytes!("blender/watch.mesh");
pub const FLASK: &[u8] = include_bytes!("blender/flask.mesh");
pub const POLE: &[u8] = include_bytes!("blender/pole.mesh");
pub const AXE: &[u8] = include_bytes!("blender/axe.mesh");
pub const SPIKES: &[u8] = include_bytes!("blender/spikes.mesh");
pub const LAMP: &[u8] = include_bytes!("blender/lamp.mesh");
pub const BAG: &[u8] = include_bytes!("blender/bag.mesh");
pub const CLIP: &[u8] = include_bytes!("blender/clip.mesh");
pub const BINOCULARS: &[u8] = include_bytes!("blender/binoculars.mesh");
pub const CRATE: &[u8] = include_bytes!("blender/crate.mesh");
pub const DISPENSER: &[u8] = include_bytes!("blender/dispenser.mesh");
pub const CUP: &[u8] = include_bytes!("blender/cup.mesh");
pub const LANTERN: &[u8] = include_bytes!("blender/lantern.mesh");
pub const BURNER: &[u8] = include_bytes!("blender/burner.mesh");
pub const PAN: &[u8] = include_bytes!("blender/pan.mesh");

pub fn triangles(data: &[u8]) -> impl Iterator<Item = ([Vec3; 3], [u8; 4])> + '_ {
    let count = u16::from_le_bytes([data[0], data[1]]) as usize;
    let (vertices, faces) = data[2..].split_at(6 * count);
    faces.chunks_exact(10).map(|face| {
        let points = [0, 2, 4].map(|i| {
            let start = 6 * u16::from_le_bytes([face[i], face[i + 1]]) as usize;
            Vec3::from(
                [start, start + 2, start + 4]
                    .map(|j| i16::from_le_bytes([vertices[j], vertices[j + 1]]) as f32 * 0.001),
            )
        });
        (points, face[6..10].try_into().unwrap())
    })
}

#[test]
fn baked_parts_have_complete_faces_and_fit_their_budgets() {
    for data in [
        PORCH,
        WINDOW_FRAME,
        BENCH,
        GARDEN,
        PACK,
        PORTRAIT,
        EYES,
        BROWS,
        LIPS,
        SHOE,
        CAP,
        SHADES,
        WATCH,
        FLASK,
        POLE,
        AXE,
        SPIKES,
        LAMP,
        BAG,
        CLIP,
        BINOCULARS,
        CRATE,
        DISPENSER,
        CUP,
        LANTERN,
        BURNER,
        PAN,
    ] {
        let n = u16::from_le_bytes([data[0], data[1]]) as usize;
        assert_eq!((data.len() - 2 - 6 * n) % 10, 0);
        let mut count = 0;
        for ([a, b, c], finish) in triangles(data) {
            assert!((b - a).cross(c - a).length_squared() > 0.);
            assert!(finish[3] <= 4);
            count += 1;
        }
        assert!((1..=1200).contains(&count));
    }
}
