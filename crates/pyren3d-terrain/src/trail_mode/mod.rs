//! « Mode Trail » (US-22): a runner on the relief, replaying a track
//! (Rejeu) or driven with the keyboard (Course libre). The pure part,
//! tested natively; the viewer does the DOM, the GPU and the frame loop.
//!
//! * [`spec`]: every number of the spec;
//! * [`speed`]: Tobler × 2, slope sampling, refusals, one free-run step;
//! * [`snap`]: snapping to the OSM trails;
//! * [`replay`]: timeline, stops, gaps, Catmull-Rom, heading, playback;
//! * [`anim`] and [`skeleton`]: clip weights, blending, posture, foot IK;
//! * [`glb`]: the runner asset reader;
//! * [`camera`]: chase camera;
//! * [`keys`], [`hud`], [`daylight`]: keys, texts and prefs, the replay sun.

pub mod anim;
pub mod camera;
pub mod daylight;
pub mod glb;
pub mod hud;
pub mod keys;
pub mod replay;
pub mod skeleton;
pub mod snap;
pub mod spec;
pub mod speed;
