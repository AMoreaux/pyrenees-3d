//! A small reader of the runner's binary glTF (GLB): nodes, one skin, the
//! skinned meshes (positions, normals, 4 joints and 4 weights per vertex,
//! vertex colours, indices) and the animation clips (linear rotation and translation
//! tracks). Only what `tools/build_runner_glb.mjs` writes is supported:
//! no textures, no morph targets, no sparse accessors, no cubic splines.

use serde_json::Value;

/// Translation, rotation (x, y, z, w) and scale of a node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trs {
    pub t: [f32; 3],
    pub r: [f32; 4],
    pub s: [f32; 3],
}

impl Default for Trs {
    fn default() -> Self {
        Self {
            t: [0.0; 3],
            r: [0.0, 0.0, 0.0, 1.0],
            s: [1.0; 3],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlbNode {
    pub name: String,
    pub parent: Option<usize>,
    pub trs: Trs,
    pub mesh: Option<usize>,
}

/// One skinned mesh, all primitives merged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlbMesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Indices into the skin's joint list.
    pub joints: Vec<[u8; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// `COLOR_0`, linear RGBA. The build script bakes the outfit there and
    /// uses the alpha as the tee-shirt mask (US-23). A primitive without it
    /// takes [`DEFAULT_VERTEX_COLOR`].
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

/// Colour of a vertex without `COLOR_0`: the material's grey, no tee-shirt.
pub const DEFAULT_VERTEX_COLOR: [f32; 4] = [0.8, 0.8, 0.8, 0.0];

impl GlbMesh {
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }
}

/// A track of one node: times (s) and values (3 or 4 floats).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub times: Vec<f32>,
    pub values: Vec<[f32; 4]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlbClip {
    pub name: String,
    pub duration: f32,
    /// Ground speed of the clip (`extras.speed_mps`), m/s.
    pub speed_mps: f32,
    /// Per node: rotation and translation tracks.
    pub rotations: Vec<Option<Track>>,
    pub translations: Vec<Option<Track>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Glb {
    pub nodes: Vec<GlbNode>,
    /// Node index of every skin joint.
    pub joints: Vec<usize>,
    /// Column-major inverse bind matrices, one per joint.
    pub inverse_bind: Vec<[f32; 16]>,
    pub meshes: Vec<GlbMesh>,
    pub clips: Vec<GlbClip>,
}

fn err(text: &str) -> String {
    format!("runner.glb: {text}")
}

struct Reader<'a> {
    json: Value,
    bin: &'a [u8],
}

impl Reader<'_> {
    fn accessor(&self, index: usize) -> Result<(Vec<f32>, usize), String> {
        let a = &self.json["accessors"][index];
        let count = a["count"].as_u64().ok_or_else(|| err("accessor count"))? as usize;
        let comps = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            _ => return Err(err("accessor type")),
        };
        let ctype = a["componentType"].as_u64().unwrap_or(0);
        let normalized = a["normalized"].as_bool().unwrap_or(false);
        let size = match ctype {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(err("component type")),
        };
        let view_index = a["bufferView"]
            .as_u64()
            .ok_or_else(|| err("sparse or empty accessor"))?;
        let view = &self.json["bufferViews"][view_index as usize];
        let offset = view["byteOffset"].as_u64().unwrap_or(0) as usize
            + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = view["byteStride"]
            .as_u64()
            .map_or(comps * size, |s| s as usize);
        let mut out = Vec::with_capacity(count * comps);
        for i in 0..count {
            for c in 0..comps {
                let at = offset + i * stride + c * size;
                let bytes = self
                    .bin
                    .get(at..at + size)
                    .ok_or_else(|| err("accessor out of the buffer"))?;
                let v = match ctype {
                    5126 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                    5125 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32,
                    5123 => {
                        let v = u16::from_le_bytes([bytes[0], bytes[1]]);
                        if normalized {
                            f32::from(v) / 65_535.0
                        } else {
                            f32::from(v)
                        }
                    }
                    5121 => {
                        if normalized {
                            f32::from(bytes[0]) / 255.0
                        } else {
                            f32::from(bytes[0])
                        }
                    }
                    5122 => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])),
                    _ => f32::from(bytes[0] as i8),
                };
                out.push(v);
            }
        }
        Ok((out, comps))
    }

    fn indices(&self, index: usize) -> Result<Vec<u32>, String> {
        // u32 indices may exceed f32 precision above 2^24: read them apart.
        let a = &self.json["accessors"][index];
        if a["componentType"].as_u64() == Some(5125) {
            let count = a["count"].as_u64().unwrap_or(0) as usize;
            let view = &self.json["bufferViews"][a["bufferView"].as_u64().unwrap_or(0) as usize];
            let offset = view["byteOffset"].as_u64().unwrap_or(0) as usize
                + a["byteOffset"].as_u64().unwrap_or(0) as usize;
            return (0..count)
                .map(|i| {
                    let at = offset + i * 4;
                    self.bin
                        .get(at..at + 4)
                        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .ok_or_else(|| err("indices out of the buffer"))
                })
                .collect();
        }
        Ok(self
            .accessor(index)?
            .0
            .into_iter()
            .map(|v| v as u32)
            .collect())
    }
}

fn floats(v: &Value, n: usize) -> Option<Vec<f32>> {
    let arr = v.as_array()?;
    (arr.len() == n).then(|| {
        arr.iter()
            .map(|x| x.as_f64().unwrap_or(0.0) as f32)
            .collect()
    })
}

fn chunks<const N: usize>(data: &[f32]) -> Vec<[f32; N]> {
    data.chunks_exact(N)
        .map(|c| {
            let mut a = [0.0; N];
            a.copy_from_slice(c);
            a
        })
        .collect()
}

/// Parses a GLB file.
pub fn parse_glb(bytes: &[u8]) -> Result<Glb, String> {
    let word = |at: usize| -> Result<u32, String> {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| err("truncated"))
    };
    if word(0)? != 0x4654_6C67 || word(4)? != 2 {
        return Err(err("not a glTF 2.0 binary"));
    }
    let json_len = word(12)? as usize;
    if word(16)? != 0x4E4F_534A {
        return Err(err("first chunk is not JSON"));
    }
    let json_bytes = bytes
        .get(20..20 + json_len)
        .ok_or_else(|| err("truncated JSON"))?;
    let json: Value = serde_json::from_slice(json_bytes).map_err(|e| err(&e.to_string()))?;
    let bin_at = 20 + json_len;
    let bin = if bytes.len() >= bin_at + 8 && word(bin_at + 4)? == 0x004E_4942 {
        let len = word(bin_at)? as usize;
        bytes
            .get(bin_at + 8..bin_at + 8 + len)
            .ok_or_else(|| err("truncated BIN"))?
    } else {
        &[][..]
    };
    let r = Reader { json, bin };
    let json = &r.json;

    let raw_nodes = json["nodes"].as_array().cloned().unwrap_or_default();
    let mut nodes: Vec<GlbNode> = raw_nodes
        .iter()
        .map(|n| {
            let mut trs = Trs::default();
            if let Some(t) = floats(&n["translation"], 3) {
                trs.t = [t[0], t[1], t[2]];
            }
            if let Some(q) = floats(&n["rotation"], 4) {
                trs.r = [q[0], q[1], q[2], q[3]];
            }
            if let Some(s) = floats(&n["scale"], 3) {
                trs.s = [s[0], s[1], s[2]];
            }
            GlbNode {
                name: n["name"].as_str().unwrap_or("").to_string(),
                parent: None,
                trs,
                mesh: n["mesh"].as_u64().map(|m| m as usize),
            }
        })
        .collect();
    for (i, n) in raw_nodes.iter().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() {
            if let Some(child) = c.as_u64().and_then(|c| nodes.get_mut(c as usize)) {
                child.parent = Some(i);
            }
        }
    }

    let skin = &json["skins"][0];
    let joints: Vec<usize> = skin["joints"]
        .as_array()
        .ok_or_else(|| err("no skin"))?
        .iter()
        .filter_map(|j| j.as_u64().map(|j| j as usize))
        .collect();
    let inverse_bind = match skin["inverseBindMatrices"].as_u64() {
        Some(a) => chunks::<16>(&r.accessor(a as usize)?.0),
        None => {
            vec![
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
                joints.len()
            ]
        }
    };
    if inverse_bind.len() != joints.len() {
        return Err(err("inverse bind matrices"));
    }

    let mut meshes = Vec::new();
    for m in json["meshes"].as_array().into_iter().flatten() {
        let mut mesh = GlbMesh {
            name: m["name"].as_str().unwrap_or("").to_string(),
            ..GlbMesh::default()
        };
        for p in m["primitives"].as_array().into_iter().flatten() {
            let attr = |name: &str| p["attributes"][name].as_u64().map(|a| a as usize);
            let base = mesh.positions.len() as u32;
            let pos = attr("POSITION").ok_or_else(|| err("POSITION"))?;
            let positions = chunks::<3>(&r.accessor(pos)?.0);
            let n = positions.len();
            mesh.positions.extend(positions);
            match attr("NORMAL") {
                Some(a) => mesh.normals.extend(chunks::<3>(&r.accessor(a)?.0)),
                None => mesh.normals.extend(std::iter::repeat_n([0.0, 1.0, 0.0], n)),
            }
            let j = chunks::<4>(
                &r.accessor(attr("JOINTS_0").ok_or_else(|| err("JOINTS_0"))?)?
                    .0,
            );
            mesh.joints.extend(
                j.iter()
                    .map(|j| [j[0] as u8, j[1] as u8, j[2] as u8, j[3] as u8]),
            );
            mesh.weights.extend(chunks::<4>(
                &r.accessor(attr("WEIGHTS_0").ok_or_else(|| err("WEIGHTS_0"))?)?
                    .0,
            ));
            match attr("COLOR_0") {
                Some(a) => {
                    let (data, comps) = r.accessor(a)?;
                    match comps {
                        4 => mesh.colors.extend(chunks::<4>(&data)),
                        3 => mesh.colors.extend(
                            chunks::<3>(&data)
                                .into_iter()
                                .map(|c| [c[0], c[1], c[2], 1.0]),
                        ),
                        _ => return Err(err("COLOR_0 type")),
                    }
                }
                None => mesh
                    .colors
                    .extend(std::iter::repeat_n(DEFAULT_VERTEX_COLOR, n)),
            }
            match p["indices"].as_u64() {
                Some(i) => mesh
                    .indices
                    .extend(r.indices(i as usize)?.into_iter().map(|i| i + base)),
                None => mesh.indices.extend(base..base + n as u32),
            }
        }
        if mesh.joints.len() != mesh.positions.len()
            || mesh.weights.len() != mesh.positions.len()
            || mesh.colors.len() != mesh.positions.len()
        {
            return Err(err("attribute counts differ"));
        }
        if mesh
            .indices
            .iter()
            .any(|&i| i as usize >= mesh.positions.len())
        {
            return Err(err("index out of range"));
        }
        if mesh
            .joints
            .iter()
            .flatten()
            .any(|&j| usize::from(j) >= joints.len())
        {
            return Err(err("joint out of range"));
        }
        meshes.push(mesh);
    }

    let mut clips = Vec::new();
    for a in json["animations"].as_array().into_iter().flatten() {
        let mut clip = GlbClip {
            name: a["name"].as_str().unwrap_or("").to_string(),
            speed_mps: a["extras"]["speed_mps"].as_f64().unwrap_or(0.0) as f32,
            rotations: vec![None; nodes.len()],
            translations: vec![None; nodes.len()],
            ..GlbClip::default()
        };
        let samplers = a["samplers"].as_array().cloned().unwrap_or_default();
        for c in a["channels"].as_array().into_iter().flatten() {
            let Some(node) = c["target"]["node"].as_u64().map(|n| n as usize) else {
                continue;
            };
            if node >= nodes.len() {
                return Err(err("channel node"));
            }
            let s = &samplers[c["sampler"].as_u64().unwrap_or(0) as usize];
            if s["interpolation"].as_str().unwrap_or("LINEAR") == "CUBICSPLINE" {
                return Err(err("cubic spline tracks are not supported"));
            }
            let times = r.accessor(s["input"].as_u64().unwrap_or(0) as usize)?.0;
            let (out, comps) = r.accessor(s["output"].as_u64().unwrap_or(0) as usize)?;
            let values: Vec<[f32; 4]> = out
                .chunks_exact(comps)
                .map(|v| [v[0], v[1], v[2], if comps == 4 { v[3] } else { 0.0 }])
                .collect();
            if values.len() != times.len() {
                return Err(err("track lengths"));
            }
            clip.duration = clip.duration.max(times.last().copied().unwrap_or(0.0));
            let track = Some(Track { times, values });
            match c["target"]["path"].as_str() {
                Some("rotation") => clip.rotations[node] = track,
                Some("translation") => clip.translations[node] = track,
                _ => {}
            }
        }
        clips.push(clip);
    }
    nodes.shrink_to_fit();
    Ok(Glb {
        nodes,
        joints,
        inverse_bind,
        meshes,
        clips,
    })
}
