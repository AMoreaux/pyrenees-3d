use super::*;
use pyren3d_terrain::{
    aventure::start,
    sortie::sim::{SimWeather, Sortie},
    trail_mode::glb::parse_glb,
};

const OUTFIT: [u8; 7] = [1, 3, 2, 2, 0, 1, 0];
const HUT: &str = "way/220270171";

// Exercise the real JS model producer in native tests, without a WebGPU device.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn grip_mesh(item: Article) -> Vec<f32> {
    let output = std::process::Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "--input-type=module",
            "-e",
            r#"
            import { gripMesh } from "./gear-models.js";
            const [id,kind,capacity] = process.argv.slice(1);
            const mesh=gripMesh(id,kind,Number(capacity));
            process.stdout.write(Buffer.from(mesh.buffer,0,mesh.byteLength));
        "#,
            "--",
            item.id,
            item.kind,
            &item.capacity.to_string(),
        ])
        .output()
        .expect("Node is required for catalogue model tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.stdout.is_empty() && output.stdout.len().is_multiple_of(40));
    output
        .stdout
        .chunks_exact(4)
        .map(|p| f32::from_ne_bytes(p.try_into().unwrap()))
        .collect()
}

fn model() -> Wardrobe {
    let glb = parse_glb(include_bytes!("../../../assets/runner.glb")).unwrap();
    let rig = Rig::from_glb(&glb).unwrap();
    Wardrobe::new(&rig, &glb.meshes[0]).unwrap()
}

fn run() -> Sortie {
    start([0., 0., 1800.], 1_798_675_200., SimWeather::None)
}

fn change(pack: &mut Pack, run: &mut Sortie, op: &str, id: &str, slot: &str) {
    // Use the simulator's own JSON object directly.
    let mut cmd = pack.view(run, None, false);
    cmd["op"] = op.into();
    cmd["id"] = id.into();
    if !slot.is_empty() {
        cmd["slot"] = slot.into();
    }
    let mut drops = 50_000;
    pack.apply(run, &mut drops, Some(HUT), false, &cmd).unwrap();
    for _ in 0..pack.busy_s() {
        pack.tick(run);
    }
}

fn redraw(model: &mut Wardrobe, look: Outfit) -> GlbMesh {
    let mut pose = [Mat4::IDENTITY.to_cols_array(); JOINTS];
    let mesh = model.update(look, &mut pose, |_, _| 0.).unwrap();
    let n = mesh.positions.len();
    assert_eq!(
        [
            mesh.normals.len(),
            mesh.weights.len(),
            mesh.colors.len(),
            mesh.joints.len()
        ],
        [n; 4]
    );
    assert!(mesh.indices.iter().all(|i| (*i as usize) < n));
    assert!(mesh.joints.iter().all(|j| usize::from(j[0]) < JOINTS));
    assert!(mesh
        .positions
        .iter()
        .chain(&mesh.normals)
        .flatten()
        .all(|v| v.is_finite()));
    // No dynamic jersey tint in Aventure. Only the original head can
    // request the procedural hairline, and never the cap or accessories.
    for (i, c) in mesh.colors.iter().enumerate() {
        if c[3] != 0. {
            assert_eq!(c[3], -1.);
            assert_eq!(model.original.joints[i][0], model.head);
            assert!(model.original.colors[i][0] >= 0.02);
        }
    }
    assert!(model.update(look, &mut pose, |_, _| 0.).is_none());
    mesh
}

#[test]
fn starting_look_uses_chosen_skin_underwear_and_hair_without_course_cap_or_shoes() {
    let rt = run().rt;
    let pack = Pack::default();
    let mut model = model();
    let look = Outfit::adventure(&rt, false, OUTFIT, &pack);
    assert!(!look.pack && look.female && look.top.is_none());
    assert_eq!(look.detail_mask(), 0);
    assert_eq!(Outfit::default().detail_mask(), 0b1111);
    let uncapped = redraw(&mut model, look);
    let skin = rgb(0xa46240);
    assert!(uncapped.colors.contains(&skin));
    let mut scalp = rgb(0xa5572d);
    scalp[3] = -1.;
    assert!(uncapped.colors.contains(&scalp));
    let bald = redraw(&mut model, Outfit::adventure(&rt, false, [0; 7], &pack));
    assert!(bald.colors.iter().all(|c| c[3] == 0.));
    assert!(uncapped.colors.contains(&rgb(0xe05c32)));
    assert!(uncapped.colors.contains(&rgb(0xa5572d)));
    for (p, c) in uncapped.positions.iter().zip(&uncapped.colors) {
        if p[1] < 0.1 {
            assert_eq!(*c, skin);
        }
    }
    let mut style = OUTFIT;
    style[6] = 1;
    let capped = redraw(&mut model, Outfit::adventure(&rt, false, style, &pack));
    // The haircut's top volume is hidden underneath the cap. Count only
    // faces from the original runner asset, excluding the new hair geometry.
    let original_faces = |mesh: &GlbMesh| {
        mesh.indices
            .chunks_exact(3)
            .filter(|t| (t[0] as usize) < model.original.positions.len())
            .count()
    };
    assert_eq!(original_faces(&capped), model.original.indices.len() / 3);
    assert!(original_faces(&uncapped) < original_faces(&capped));
    let other = redraw(
        &mut model,
        Outfit::adventure(&rt, false, [0, 0, 5, 3, 1, 2, 0], &pack),
    );
    assert_ne!(other.positions, uncapped.positions);
    let mut pose = [Mat4::IDENTITY.to_cols_array(); JOINTS];
    let bare_model = model
        .update(Outfit::default(), &mut pose, |_, _| 0.)
        .unwrap();
    assert_eq!(bare_model.colors, model.original.colors);
    assert_eq!(bare_model.indices, model.original.indices);
}

#[test]
fn the_belt_has_no_shoulder_straps() {
    let mut run = run();
    let mut pack = Pack::default();
    change(&mut pack, &mut run, "buy", "ceinture-trail-2", "worn");
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    assert!(!look.gesture_gear().straps);
    assert!(look.snow_gear().bag.is_empty());
}

#[test]
fn bag_and_grips_are_independent_while_breaking_camp() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    change(&mut pack, &mut run, "buy", "sac-rando-20", "worn");
    change(
        &mut pack,
        &mut run,
        "buy",
        "salomon-soft-flask-250-28",
        "hand",
    );
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let mut folding = look;
    folding.free_hands();
    let mesh = redraw(&mut model, folding);
    assert!(mesh.joints.iter().any(|j| j[0] as usize == BAG));
    assert!(mesh
        .joints
        .iter()
        .all(|j| !(LEFT..=RIGHT).contains(&usize::from(j[0]))));
    let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
    joints[model.back as usize] = Mat4::from_translation(Vec3::Y).to_cols_array();
    assert!(model.update(folding, &mut joints, |_, _| 0.).is_none());
    assert_eq!(joints[BAG], joints[model.back as usize]);
    assert_eq!(look, Outfit::adventure(&run.rt, false, OUTFIT, &pack));
    assert_ne!(look, folding);
}

#[test]
fn flasks_differ_by_size_follow_the_grip_then_move_to_the_pocket() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    let mut sizes = Vec::new();
    for id in ["salomon-soft-flask-250-28", "salomon-soft-flask-500-42"] {
        change(&mut pack, &mut run, "buy", id, "hand");
        let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
        assert!(!look.pack);
        let mesh = redraw(&mut model, look);
        let top = mesh
            .joints
            .iter()
            .zip(&mesh.positions)
            .filter(|(j, _)| j[0] as usize == LEFT)
            .map(|(_, p)| p[1])
            .reduce(f32::max)
            .unwrap();
        sizes.push(top);
        change(&mut pack, &mut run, "move", id, "reserve");
    }
    assert!(sizes[0] < sizes[1]);
    let id = "salomon-soft-flask-500-42";
    change(&mut pack, &mut run, "buy", "salomon-adv-skin-5", "worn");
    change(&mut pack, &mut run, "move", id, "pocket");
    let pocket = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    assert!(pocket.pack);
    assert_eq!(pocket.flasks, 1);
    let worn = redraw(&mut model, pocket);
    assert!(worn
        .joints
        .iter()
        .all(|j| !(LEFT..=RIGHT).contains(&usize::from(j[0]))));
    change(&mut pack, &mut run, "move", id, "bag");
    let stored = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let inside = redraw(&mut model, stored);
    assert!(inside.positions.len() < worn.positions.len());
    change(&mut pack, &mut run, "move", id, "reserve");
    assert_eq!(Outfit::adventure(&run.rt, false, OUTFIT, &pack), stored);
}

#[test]
fn remote_outfit_does_not_expose_the_contents_of_a_bag_or_local_wardrobe() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    let id = "salomon-soft-flask-500-42";
    change(&mut pack, &mut run, "buy", "salomon-adv-skin-5", "worn");
    change(&mut pack, &mut run, "buy", id, "pocket");
    let local = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let wire = local.public_look();
    assert!(wire.to_string().contains(id));
    let remote = Outfit::remote_look(&wire).unwrap();
    assert_eq!(local, remote);
    let mut pose = [Mat4::IDENTITY.to_cols_array(); JOINTS];
    let mut slot = Outfit::default();
    assert!(model.for_slot(&mut slot, remote, &mut pose).is_some());
    assert!(model.for_slot(&mut slot, remote, &mut pose).is_none());
    let styled = Outfit {
        diorama: true,
        ..remote
    };
    assert_eq!(styled.public_look(), wire);
    let dressed = model.for_slot(&mut slot, styled, &mut pose).unwrap();
    assert!(model.for_slot(&mut slot, styled, &mut pose).is_none());
    assert_eq!(model.last, Outfit::default());
    let local_mesh = redraw(&mut model, styled);
    assert_eq!(dressed.positions, local_mesh.positions);
    assert_eq!(dressed.colors, local_mesh.colors);
    let plain = model.for_slot(&mut slot, remote, &mut pose).unwrap();
    assert!(plain.positions.len() < dressed.positions.len());
    assert_eq!(model.last, styled);
    change(&mut pack, &mut run, "move", id, "bag");
    let mut hidden = Outfit::adventure(&run.rt, false, OUTFIT, &pack).public_look();
    assert!(!hidden.to_string().contains(id));
    hidden["style"][1] = 255.into();
    assert_eq!(Outfit::remote_look(&hidden), None);
}

#[test]
fn active_layers_and_external_tools_follow_the_equipment_slots() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    let shell = "kiprun-run-900-pluie-h";
    let axe = "petzl-ride-45";
    for (id, slot) in [
        ("sac-alpinisme-35", "worn"),
        ("salomon-speedcross-6", "worn"),
        ("frontale-endurance", "worn"),
        ("jumelles-8", "worn"),
        ("baudrier", "worn"),
        ("petzl-vasak-leverlock-fil", "worn"),
        ("kiprun-trail-carbone-130", "strap"),
        (shell, "worn"),
        (axe, "hand"),
    ] {
        change(&mut pack, &mut run, "buy", id, slot);
    }
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let gear = look.gesture_gear();
    assert!(gear.straps && gear.jacket && gear.occupied);
    assert_eq!(look.detail_mask(), 0b0011);
    let snowy = look.snow_gear();
    assert_eq!(snowy.shirt, shell);
    assert_eq!(snowy.bag, "sac-alpinisme-35");
    assert!(snowy.hood);
    assert_eq!(look.axe, Place::On);
    assert_eq!(look.spikes, Place::On);
    assert!(look.waterproof);
    let held = redraw(&mut model, look);
    assert!(held.indices.chunks_exact(3).all(|tri| {
        let body = |i: u32| (i as usize) < model.body_vertices();
        tri.iter().all(|&i| body(i) == body(tri[0]))
    }));
    assert!(held.joints.iter().any(|j| usize::from(j[0]) == RIGHT));
    change(&mut pack, &mut run, "move", axe, "strap");
    change(&mut pack, &mut run, "move", shell, "bag");
    let packed = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let gear = packed.gesture_gear();
    assert!(gear.straps && !gear.jacket && !gear.occupied);
    assert_eq!(packed.top, None);
    assert_eq!(packed.detail_mask(), 0b0010);
    assert!(!packed.snow_gear().hood && packed.snow_gear().shirt.is_empty());
    assert_eq!(packed.snow_gear().bag, snowy.bag);
    let attached = redraw(&mut model, packed);
    assert!(attached
        .joints
        .iter()
        .all(|j| !(LEFT..=RIGHT).contains(&usize::from(j[0]))));
    change(
        &mut pack,
        &mut run,
        "move",
        "kiprun-trail-carbone-130",
        "hand",
    );
    let poles = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let mesh = redraw(&mut model, poles);
    assert!(mesh.joints.iter().any(|j| usize::from(j[0]) == LEFT));
    assert!(mesh.joints.iter().any(|j| usize::from(j[0]) == RIGHT));
    let length = poles.pole_length().unwrap();
    assert!(length > 1.2);
    assert_eq!(packed.pole_length(), None);
    let mut joints = [Mat4::from_translation(Vec3::Y).to_cols_array(); JOINTS];
    let tips = [Vec3::new(0.42, 0.12, 0.24), Vec3::new(-0.41, -0.05, -0.32)];
    Wardrobe::aim_poles(&mut joints, tips, length);
    for (i, tip) in tips.into_iter().enumerate() {
        let pole = Mat4::from_cols_array(&joints[LEFT + i]);
        assert!(pole.transform_point3(-Vec3::Y * length).distance(tip) < 0.001);
        assert_eq!(pole.w_axis.truncate(), Vec3::Y);
    }
    joints[BAG] = Mat4::IDENTITY.to_cols_array();
    Wardrobe::fold_poles(&mut joints, 1.);
    for j in [LEFT, RIGHT] {
        let held = Mat4::from_cols_array(&joints[j]);
        assert!(held.w_axis.z < -0.25 && held.y_axis.length() < 0.4);
    }
    assert_eq!(Outfit::adventure(&run.rt, false, OUTFIT, &pack), poles);
}

#[test]
fn worn_shorts_change_the_mesh_and_are_visible_to_other_players() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    let before = redraw(&mut model, Outfit::adventure(&run.rt, false, OUTFIT, &pack));
    change(&mut pack, &mut run, "buy", "short-thermique", "");
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    assert_eq!(Outfit::remote_look(&look.public_look()), Some(look));
    let after = redraw(&mut model, look);
    assert_ne!(before.colors, after.colors);
}

#[test]
fn public_lamp_tracks_the_switch_and_requires_a_real_headlamp() {
    let mut run = run();
    let mut pack = Pack::default();
    let id = "frontale-compacte";
    change(&mut pack, &mut run, "buy", id, "worn");
    for mode in [1_u8, 2, 3, 0] {
        let mut cmd = pack.view(&run, None, false);
        cmd["op"] = "light".into();
        cmd["mode"] = mode.into();
        let mut drops = 0;
        pack.apply(&mut run, &mut drops, None, false, &cmd).unwrap();
        let local = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
        assert_eq!(local.headlamp(), mode);
        let mut wire = local.public_look();
        assert_eq!(Outfit::remote_look(&wire).unwrap().headlamp(), mode);
        for invalid in ["", "sac-rando-20"] {
            wire["models"][2] = invalid.into();
            assert_eq!(Outfit::remote_look(&wire).unwrap().headlamp(), 0);
        }
    }
}

#[test]
fn axe_switches_hands_in_both_local_and_shared_looks() {
    let mut run = run();
    let mut pack = Pack::default();
    let axe = "petzl-ride-45";
    change(&mut pack, &mut run, "buy", axe, "hand");
    change(
        &mut pack,
        &mut run,
        "buy",
        "salomon-soft-flask-500-42",
        "hand",
    );
    let cmd = serde_json::json!({"op":"move","id":axe,"slot":"hand","side":"left"});
    pack.apply(&mut run, &mut 0, None, false, &cmd).unwrap();
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let public = look.public_look();
    assert_eq!(public["models"][6], axe);
    assert_eq!(public["models"][7], "salomon-soft-flask-500-42");
    assert_eq!(Outfit::remote_look(&public).unwrap(), look);
}

#[test]
fn storage_pose_uses_the_real_pack_and_resumes_at_the_saved_tick() {
    let glb = parse_glb(include_bytes!("../../../assets/runner.glb")).unwrap();
    let rig = Rig::from_glb(&glb).unwrap();
    let mut wardrobe = model();
    let mut run = run();
    let mut pack = Pack::default();
    let bar = "clif-bar-chocolate-chip";
    change(&mut pack, &mut run, "buy", "sac-rando-20", "worn");
    change(&mut pack, &mut run, "buy", bar, "bag");
    change(
        &mut pack,
        &mut run,
        "buy",
        "kiprun-trail-carbone-120",
        "hand",
    );
    let cmd = serde_json::json!({"op":"move","id":bar,"slot":"shortleft"});
    change(&mut pack, &mut run, "buy", "short-trail", "worn");
    pack.apply(&mut run, &mut 0, None, false, &cmd).unwrap();
    let mut clock = StorageClock::default();
    let mut acc = Default::default();
    let mut previous: Option<Vec3> = None;
    let mut zipper = false;
    let mut rummage = false;
    for frame in 0..400 {
        let Some(motion) = clock.sample(&pack) else {
            break;
        };
        let cue = motion.sound();
        zipper |= cue["zip"].as_f64().is_some_and(|x| x > 0. && x < 1.);
        let mut look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
        let mut pose = rig.sample(0, 0.);
        motion.pose(&rig, &mut pose, look, 0.06);
        let mut joints = [[0.; 16]; JOINTS];
        for (slot, m) in joints.iter_mut().zip(rig.skin_matrices(&pose)) {
            *slot = m;
        }
        motion.prepare(&mut look);
        wardrobe.update(look, &mut joints, |_, _| 0.06);
        motion.equipment(&wardrobe, look, &mut joints, |_, _| 0.06);
        assert!(joints.iter().flatten().all(|n| n.is_finite()));
        let bag = Mat4::from_cols_array(&joints[BAG]);
        let pos = bag.transform_point3(Vec3::new(0., 1.292, -0.147));
        if let Some(last) = previous {
            assert!(pos.distance(last) < 0.12, "{frame}: {last:?} {pos:?}");
        }
        previous = Some(pos);
        if frame == 0 {
            assert_eq!(joints[BAG], joints[wardrobe.back as usize]);
        }
        if cue["zip"] == 1. {
            assert!((pos.y - 0.06 - 0.237).abs() < 0.001);
            assert_ne!(joints[FLAP], joints[BAG]);
            assert_ne!(joints[STRAPS], joints[BAG]);
            assert!(joints[LEFT][12] > 0.4 && joints[RIGHT][12] < -0.4);
            let face = Mat4::from_cols_array(&joints[wardrobe.head as usize])
                .transform_point3(Vec3::new(0., 1.61, 0.11));
            let lid =
                Mat4::from_cols_array(&joints[FLAP]).transform_point3(Vec3::new(0., 1.497, -0.175));
            assert!(face.distance(lid) > 0.21, "{face:?} {lid:?}");
            assert!(motion.camera(Vec3::ZERO, 0., 0.46).unwrap().2 > 3.);
            rummage |= Mat4::from_cols_array(&joints[ITEM]).x_axis.length() > 0.9;
        }
        let step = pyren3d_terrain::aventure::frame(&mut acc, 1. / 60.);
        clock.advance(step);
        for _ in 0..step.steps {
            pack.tick(&mut run);
        }
        if frame == 160 {
            let before = clock.sample(&pack).unwrap().sound();
            pack = serde_json::from_value(serde_json::to_value(&pack).unwrap()).unwrap();
            assert_eq!(clock.sample(&pack).unwrap().sound(), before);
        }
    }
    assert!(zipper && rummage);
    assert_eq!(pack.busy_s(), 0);
    assert!(clock.sample(&pack).is_none());
    let eat = serde_json::json!({"op":"eat","id":bar});
    assert_eq!(
        pack.apply(&mut run, &mut 0, None, false, &eat),
        Err("Libère une main.")
    );
    change(
        &mut pack,
        &mut run,
        "move",
        "kiprun-trail-carbone-120",
        "strap",
    );
    clock.start(pack.quick_action(&eat));
    pack.apply(&mut run, &mut 0, None, false, &eat).unwrap();
    let mut moved = false;
    for _ in 0..110 {
        let Some(motion) = clock.sample(&pack) else {
            break;
        };
        assert!(motion.quick() && motion.camera(Vec3::ZERO, 0., 1.).is_none());
        let mut pose = rig.sample(1, 0.24);
        let g = rig.globals(&pose);
        motion.pose(
            &rig,
            &mut pose,
            Outfit::adventure(&run.rt, false, OUTFIT, &pack),
            0.,
        );
        let after = rig.globals(&pose);
        for name in ["foot_l", "foot_r", "hand_r"] {
            let i = rig.names.iter().position(|n| n == name).unwrap();
            assert_eq!(g[i], after[i]);
        }
        let i = rig.names.iter().position(|n| n == "hand_l").unwrap();
        moved |= g[i] != after[i];
        clock.advance(pyren3d_terrain::aventure::frame(&mut acc, 1. / 60.));
    }
    assert!(moved && clock.sample(&pack).is_none());
}

#[test]
fn the_last_snack_keeps_its_catalogue_mesh_from_pocket_to_palm() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    change(&mut pack, &mut run, "buy", "short-trail", "worn");
    let faces = |m: &GlbMesh, joint: usize| {
        m.joints
            .iter()
            .enumerate()
            .filter(|(_, j)| j[0] as usize == joint)
            .map(|(i, _)| (m.positions[i], m.colors[i]))
            .collect::<Vec<_>>()
    };
    for id in ["clif-bar-chocolate-chip", "maurten-gel-100"] {
        change(&mut pack, &mut run, "buy", id, "hand");
        let held = redraw(&mut model, Outfit::adventure(&run.rt, false, OUTFIT, &pack));
        let expected = faces(&held, LEFT);
        assert!(expected.len() > 100);
        change(&mut pack, &mut run, "move", id, "shortleft");
        let eat = serde_json::json!({"op":"eat","id":id});
        let mut clock = StorageClock::default();
        clock.start(pack.quick_action(&eat));
        pack.apply(&mut run, &mut 0, None, false, &eat).unwrap();
        assert_eq!(pack.count(id), 0);
        let mut look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
        let public = look.public_look();
        clock.sample(&pack).unwrap().prepare(&mut look);
        assert_eq!(look.public_look(), public);
        let lifted = redraw(&mut model, look);
        assert_eq!(faces(&lifted, ITEM), expected);
        assert!(faces(&lifted, LEFT).is_empty());
    }
}

#[test]
fn rappel_tracks_the_anchor_without_rebuilding_the_mesh() {
    let mut model = model();
    let mut look = Outfit::adventure(&run().rt, false, OUTFIT, &Pack::default());
    look.attach_rappel(true);
    let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
    let mesh = model.update(look, &mut joints, |_, _| 0.).unwrap();
    assert!(mesh.joints.iter().any(|j| usize::from(j[0]) == LEFT));
    for anchor in [Vec3::new(0., 6., 2.), Vec3::new(1., 11., 4.)] {
        model.aim_rope(&mut joints, anchor);
        assert!(
            Mat4::from_cols_array(&joints[LEFT])
                .transform_point3(Vec3::Y)
                .distance(anchor)
                < 0.001
        );
        assert!(model.update(look, &mut joints, |_, _| 0.).is_none());
    }
    look.attach_rappel(false);
    assert!(model.update(look, &mut joints, |_, _| 0.).is_some());
}

#[test]
fn diorama_rebuilds_once_and_preserves_bare_feet_and_skinning() {
    let mut wardrobe = model();
    let mut look = Outfit::adventure(&run().rt, false, OUTFIT, &Pack::default());
    let plain = redraw(&mut wardrobe, look);
    look.diorama = true;
    let sculpted = redraw(&mut wardrobe, look);
    let n = plain.positions.len();
    assert!(sculpted.positions.len() > n);
    assert_eq!(plain.joints, sculpted.joints[..n]);
    assert_eq!(plain.weights, sculpted.weights[..n]);
    for (a, b) in plain.positions.iter().zip(&sculpted.positions) {
        if a[1] < 0.23 {
            assert_eq!(a, b);
        }
    }
    look.diorama = false;
    assert_eq!(plain.positions, redraw(&mut wardrobe, look).positions);
}

#[test]
fn baked_tools_retain_the_catalogue_lengths_and_grip_slots() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    let poles = "kiprun-trail-carbone-130";
    change(&mut pack, &mut run, "buy", "sac-alpinisme-35", "worn");
    change(&mut pack, &mut run, "buy", poles, "hand");
    let draw = |model: &mut Wardrobe, run: &Sortie, pack: &Pack| {
        redraw(model, Outfit::adventure(&run.rt, false, OUTFIT, pack))
    };
    let reach = |mesh: &GlbMesh, j: usize| {
        mesh.joints
            .iter()
            .zip(&mesh.positions)
            .filter(|(js, _)| js[0] as usize == j)
            .map(|(_, p)| -p[1])
            .fold(0., f32::max)
    };
    let held = draw(&mut model, &run, &pack);
    for j in [LEFT, RIGHT] {
        assert!((reach(&held, j) - 1.22).abs() < 0.001);
    }
    change(&mut pack, &mut run, "move", poles, "strap");
    change(&mut pack, &mut run, "buy", "petzl-ride-45", "hand");
    let ice = draw(&mut model, &run, &pack);
    assert!((reach(&ice, RIGHT).max(reach(&ice, LEFT)) - 0.45).abs() < 0.001);
}

mod actions;
mod volume;
