//! « Détail du relief » (US-15): the four slider steps, the GPU-based default,
//! what is remembered between visits, and a guard against a slow GPU.
//!
//! Everything here is pure so it runs in the native tests. The viewer only
//! reads `localStorage` and the WebGL renderer string and passes them in.

/// `localStorage` key of the chosen step.
pub const RELIEF_STORAGE_KEY: &str = "pyren3d.reliefDetail";

/// One step of the slider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReliefDetail {
    pub index: u8,
    /// French label under the slider.
    pub label: &'static str,
    /// Deepest quadtree level this step may load. 4 is the GLO-30 base.
    pub max_level: u32,
    /// A base tile splits while the camera is closer than this many tile sizes.
    pub split_factor: f64,
    /// Same, for splits that land on a fine (MDT05) level.
    pub fine_split_factor: f64,
    /// Mesh vertices every `mesh_stride` posts. 1 draws every post.
    pub mesh_stride: u32,
}

pub const RELIEF_LEVELS: [ReliefDetail; 4] = [
    ReliefDetail {
        index: 0,
        label: "Économe",
        max_level: 4,
        split_factor: 2.8,
        fine_split_factor: 0.0,
        mesh_stride: 2,
    },
    ReliefDetail {
        index: 1,
        label: "Équilibré",
        max_level: 4,
        split_factor: 4.0,
        fine_split_factor: 0.0,
        mesh_stride: 1,
    },
    ReliefDetail {
        index: 2,
        label: "Détaillé",
        max_level: 5,
        split_factor: 4.0,
        fine_split_factor: 2.0,
        mesh_stride: 1,
    },
    ReliefDetail {
        index: 3,
        label: "Maximal",
        max_level: 6,
        split_factor: 4.0,
        fine_split_factor: 2.5,
        mesh_stride: 1,
    },
];

/// Step used when nothing is stored and the GPU is not known to be capable.
pub const CONSERVATIVE_LEVEL: u8 = 1;

pub fn relief_detail(index: u8) -> &'static ReliefDetail {
    &RELIEF_LEVELS[usize::from(index).min(RELIEF_LEVELS.len() - 1)]
}

impl ReliefDetail {
    /// Deepest level that may be loaded, never above what the tileset has and
    /// never below its base (the base is always complete).
    pub fn effective_max_level(&self, base_max_level: u32, tileset_max_level: u32) -> u32 {
        self.max_level
            .min(tileset_max_level)
            .max(base_max_level.min(tileset_max_level))
    }

    /// Mesh stride that divides `segments`, so a tile still ends on its edge
    /// and neighbouring tiles keep sharing border vertices.
    pub fn effective_stride(&self, segments: u32) -> u32 {
        let mut stride = self.mesh_stride.max(1).min(segments.max(1));
        while stride > 1 && (segments / stride) * stride != segments {
            stride -= 1;
        }
        stride
    }

    /// Split factor for a split whose children sit on `child_level`.
    pub fn split_for(&self, child_level: u32, fine_min_level: u32) -> f64 {
        if child_level >= fine_min_level {
            self.fine_split_factor
        } else {
            self.split_factor
        }
    }
}

/// Parse what `localStorage` returned. Anything that is not a step is ignored.
pub fn parse_stored(value: Option<&str>) -> Option<u8> {
    let index: u8 = value?.trim().parse().ok()?;
    (usize::from(index) < RELIEF_LEVELS.len()).then_some(index)
}

pub fn stored_value(index: u8) -> String {
    index.min(RELIEF_LEVELS.len() as u8 - 1).to_string()
}

/// What the WebGL renderer string tells about the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuClass {
    /// SwiftShader, llvmpipe, Microsoft Basic Render: the CPU draws.
    Software,
    /// Intel and phone GPUs: they share memory and bandwidth with the CPU.
    Integrated,
    /// Not recognised, or hidden by the browser.
    Unknown,
    /// NVIDIA GeForce / RTX / Quadro, AMD Radeon RX / Pro, Apple silicon.
    Discrete,
}

pub fn classify_renderer(renderer: &str) -> GpuClass {
    let name = renderer.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| name.contains(needle));
    if name.trim().is_empty() {
        return GpuClass::Unknown;
    }
    if has(&[
        "swiftshader",
        "llvmpipe",
        "softpipe",
        "software",
        "basic render",
        "mesa offscreen",
        "lavapipe",
    ]) {
        return GpuClass::Software;
    }
    if has(&[
        "intel",
        "uhd",
        "iris",
        "adreno",
        "mali",
        "powervr",
        "videocore",
        "vivante",
        "tegra",
        "llvm",
    ]) {
        return GpuClass::Integrated;
    }
    if has(&[
        "geforce",
        "rtx",
        "gtx",
        "quadro",
        "nvidia",
        "radeon rx",
        "radeon pro",
        "arc a",
    ]) {
        return GpuClass::Discrete;
    }
    if name.contains("apple m") {
        return GpuClass::Discrete;
    }
    GpuClass::Unknown
}

/// Step chosen when nothing is stored. Only a recognised discrete GPU starts
/// on a fine level; « Maximal » is left to the user.
pub fn default_level(class: GpuClass) -> u8 {
    match class {
        GpuClass::Software => 0,
        GpuClass::Integrated | GpuClass::Unknown => CONSERVATIVE_LEVEL,
        GpuClass::Discrete => 2,
    }
}

/// The step to start with: the stored one, else the GPU default.
pub fn initial_level(stored: Option<&str>, class: GpuClass) -> (u8, bool) {
    match parse_stored(stored) {
        Some(index) => (index, true),
        None => (default_level(class), false),
    }
}

/// Whether the CNIG credit must be on screen: a fine level may be loaded and
/// at least one fine tile is available.
pub fn fine_credit_visible(cap: u32, fine_min_level: u32, fine_tiles_loaded: usize) -> bool {
    cap >= fine_min_level && fine_tiles_loaded > 0
}

/// Watches frame times. A GPU that cannot keep up must not stay on the finest
/// step: after a window of slow frames the caller lowers the step by one.
#[derive(Clone, Debug)]
pub struct FrameGovernor {
    sum_ms: f64,
    frames: u32,
    elapsed_ms: f64,
}

/// Average frame time above which the step comes down (about 22 fps).
pub const SLOW_FRAME_MS: f64 = 45.0;
const WINDOW_MS: f64 = 3_000.0;
const MIN_FRAMES: u32 = 24;
/// A frame longer than this is a hidden tab or a stall, not a slow GPU.
const IGNORED_FRAME_MS: f64 = 500.0;

impl Default for FrameGovernor {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameGovernor {
    pub fn new() -> Self {
        Self {
            sum_ms: 0.0,
            frames: 0,
            elapsed_ms: 0.0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Feed one frame. `true` once a window of frames averaged above
    /// [`SLOW_FRAME_MS`]: lower the step now. The window then restarts.
    pub fn push(&mut self, frame_ms: f64) -> bool {
        if !frame_ms.is_finite() || frame_ms <= 0.0 || frame_ms > IGNORED_FRAME_MS {
            return false;
        }
        self.sum_ms += frame_ms;
        self.frames += 1;
        self.elapsed_ms += frame_ms;
        if self.elapsed_ms < WINDOW_MS || self.frames < MIN_FRAMES {
            return false;
        }
        let slow = self.sum_ms / f64::from(self.frames) > SLOW_FRAME_MS;
        self.reset();
        slow
    }
}

/// Step after the governor fired, never below 0.
pub fn step_down(index: u8) -> u8 {
    index.saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_steps_scale_the_split_and_the_mesh() {
        assert_eq!(RELIEF_LEVELS.len(), 4);
        for pair in RELIEF_LEVELS.windows(2) {
            assert!(pair[0].max_level <= pair[1].max_level);
            assert!(pair[0].split_factor <= pair[1].split_factor);
            assert!(pair[0].fine_split_factor <= pair[1].fine_split_factor);
            assert!(pair[0].mesh_stride >= pair[1].mesh_stride);
        }
        // The lightest step draws a looser mesh and splits later.
        assert!(RELIEF_LEVELS[0].mesh_stride > RELIEF_LEVELS[3].mesh_stride);
        assert!(RELIEF_LEVELS[0].split_factor < RELIEF_LEVELS[3].split_factor);
        // Steps 0 and 1 never ask for a fine tile.
        assert_eq!(RELIEF_LEVELS[0].max_level, 4);
        assert_eq!(RELIEF_LEVELS[1].max_level, 4);
        assert_eq!(RELIEF_LEVELS[3].max_level, 6);
        // « Équilibré » is today's behaviour.
        assert_eq!(RELIEF_LEVELS[1].split_factor, 4.0);
    }

    #[test]
    fn the_cap_never_drops_below_the_base_nor_exceeds_the_tileset() {
        for step in &RELIEF_LEVELS {
            let cap = step.effective_max_level(4, 6);
            assert!((4..=6).contains(&cap), "{cap}");
            // A GLO-30-only tileset: every step stays on the base.
            assert_eq!(step.effective_max_level(4, 4), 4);
        }
        assert_eq!(RELIEF_LEVELS[3].effective_max_level(4, 6), 6);
        assert_eq!(RELIEF_LEVELS[2].effective_max_level(4, 6), 5);
        assert_eq!(RELIEF_LEVELS[0].effective_max_level(4, 6), 4);
    }

    #[test]
    fn the_stride_always_divides_the_segments() {
        for segments in [1u32, 2, 3, 4, 8, 64, 63] {
            for step in &RELIEF_LEVELS {
                let stride = step.effective_stride(segments);
                assert!(stride >= 1);
                assert_eq!(segments % stride, 0, "{segments} / {stride}");
            }
        }
        assert_eq!(RELIEF_LEVELS[0].effective_stride(64), 2);
        assert_eq!(RELIEF_LEVELS[3].effective_stride(64), 1);
    }

    #[test]
    fn split_factor_depends_on_the_child_level() {
        let step = &RELIEF_LEVELS[3];
        assert_eq!(step.split_for(3, 5), 4.0);
        assert_eq!(step.split_for(5, 5), 2.5);
    }

    #[test]
    fn the_slider_survives_a_reload() {
        for step in 0..4u8 {
            let saved = stored_value(step);
            assert_eq!(parse_stored(Some(&saved)), Some(step));
        }
        assert_eq!(parse_stored(None), None);
        assert_eq!(parse_stored(Some("")), None);
        assert_eq!(parse_stored(Some("4")), None);
        assert_eq!(parse_stored(Some("-1")), None);
        assert_eq!(parse_stored(Some("très")), None);
        assert_eq!(parse_stored(Some(" 2 ")), Some(2));
        assert_eq!(stored_value(9), "3");
    }

    #[test]
    fn the_stored_choice_wins_over_the_gpu_default() {
        assert_eq!(initial_level(Some("3"), GpuClass::Software), (3, true));
        assert_eq!(initial_level(Some("0"), GpuClass::Discrete), (0, true));
        assert_eq!(initial_level(None, GpuClass::Discrete), (2, false));
        assert_eq!(
            initial_level(Some("junk"), GpuClass::Integrated),
            (1, false)
        );
    }

    #[test]
    fn the_renderer_probe_is_conservative() {
        let cases = [
            (
                "ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (Subzero)), SwiftShader driver)",
                GpuClass::Software,
            ),
            ("llvmpipe (LLVM 15.0.7, 256 bits)", GpuClass::Software),
            ("Microsoft Basic Render Driver", GpuClass::Software),
            (
                "ANGLE (Intel, Intel(R) UHD Graphics 620 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                GpuClass::Integrated,
            ),
            (
                "Mesa Intel(R) Iris(R) Xe Graphics (TGL GT2)",
                GpuClass::Integrated,
            ),
            ("Adreno (TM) 650", GpuClass::Integrated),
            (
                "ANGLE (NVIDIA, NVIDIA GeForce RTX 3070 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                GpuClass::Discrete,
            ),
            (
                "ANGLE (AMD, AMD Radeon RX 6700 XT Direct3D11 vs_5_0 ps_5_0, D3D11)",
                GpuClass::Discrete,
            ),
            (
                "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)",
                GpuClass::Discrete,
            ),
            ("", GpuClass::Unknown),
            ("WebKit WebGL", GpuClass::Unknown),
            (
                "ANGLE (AMD, AMD Radeon(TM) Graphics, D3D11)",
                GpuClass::Unknown,
            ),
        ];
        for (renderer, class) in cases {
            assert_eq!(classify_renderer(renderer), class, "{renderer}");
        }
        assert_eq!(default_level(GpuClass::Software), 0);
        assert_eq!(default_level(GpuClass::Integrated), 1);
        assert_eq!(default_level(GpuClass::Unknown), 1);
        assert_eq!(default_level(GpuClass::Discrete), 2);
        // No default is the finest step.
        for class in [
            GpuClass::Software,
            GpuClass::Integrated,
            GpuClass::Unknown,
            GpuClass::Discrete,
        ] {
            assert!(default_level(class) < 3);
        }
    }

    #[test]
    fn the_credit_shows_only_when_fine_tiles_can_be_used() {
        assert!(!fine_credit_visible(4, 5, 100));
        assert!(!fine_credit_visible(6, 5, 0));
        assert!(fine_credit_visible(5, 5, 1));
        assert!(fine_credit_visible(6, 5, 200));
    }

    #[test]
    fn a_slow_gpu_steps_down_but_a_fast_one_stays() {
        let mut governor = FrameGovernor::new();
        let mut fired = false;
        for _ in 0..80 {
            fired |= governor.push(80.0);
        }
        assert!(fired, "80 ms frames over 3 s lower the step");

        let mut governor = FrameGovernor::new();
        for _ in 0..400 {
            assert!(!governor.push(16.7));
        }
        // A stall or a hidden tab is not a slow GPU.
        let mut governor = FrameGovernor::new();
        for _ in 0..400 {
            assert!(!governor.push(2_000.0));
        }
        // Never a verdict on a handful of frames.
        let mut governor = FrameGovernor::new();
        assert!(!governor.push(400.0));
        assert!(!governor.push(400.0));
    }

    #[test]
    fn stepping_down_stops_at_zero() {
        assert_eq!(step_down(3), 2);
        assert_eq!(step_down(1), 0);
        assert_eq!(step_down(0), 0);
        // From the finest step, three verdicts reach the lightest one.
        let mut level = 3;
        for _ in 0..3 {
            level = step_down(level);
        }
        assert_eq!(level, 0);
    }
}
