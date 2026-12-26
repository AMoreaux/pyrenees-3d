use super::*;
use pyren3d_terrain::{
    aventure::pack::{StorageAction, StorageGesture::*},
    trail_mode::anim::target_weights,
};
use serde_json::json;

const FLASK: &str = "salomon-soft-flask-500-42";

fn sip() -> StorageAction {
    StorageAction {
        gesture: Drink,
        id: FLASK,
        slot: "hand",
        source: "hand",
        hand: Some(0),
        target: "",
        consuming: true,
        stowing: false,
        total: 0,
        handling: 0,
    }
}

fn rig() -> Rig {
    Rig::from_glb(&parse_glb(include_bytes!("../../../../assets/runner.glb")).unwrap()).unwrap()
}

fn sample(
    rig: &Rig,
    wardrobe: &mut Wardrobe,
    mut look: Outfit,
    motion: Handling,
    phase: f32,
) -> (Vec3, [Mat4; JOINTS]) {
    let mut pose = rig.blend(
        target_weights(if motion.quick() { 3.67 } else { 0. }, 0.),
        [phase; 4],
    );
    if !motion.quick() {
        motion.pose(rig, &mut pose, look, 0.);
    }
    let before = rig.skin_matrices(&pose);
    motion.contact(rig, &mut pose, look);
    let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
    for (dst, m) in joints.iter_mut().zip(rig.skin_matrices(&pose)) {
        *dst = m;
    }
    for foot in wardrobe.feet {
        assert_eq!(before[foot as usize], joints[foot as usize]);
    }
    motion.prepare(&mut look);
    wardrobe.update(look, &mut joints, |_, _| 0.);
    motion.equipment(wardrobe, look, &mut joints, |_, _| 0.);
    wardrobe.face(
        look,
        &mut joints,
        Expression::default().handling(Some(motion)),
    );
    assert!(joints.iter().flatten().all(|v| v.is_finite()));
    (rig.mouth(&pose), joints.map(|m| Mat4::from_cols_array(&m)))
}

#[test]
fn the_actual_tip_stays_at_the_lips_on_either_stride_and_hand() {
    let rig = rig();
    let mut wardrobe = model();
    let adventure = Outfit::adventure(&run().rt, false, OUTFIT, &Pack::default());
    for (hand, side) in [(0, 1.), (1, -1.)] {
        for (gesture, id, look, tip) in [
            (Drink, FLASK, adventure, Vec3::Y * 0.121),
            (Drink, FLASK, Outfit::trail_vest(), Vec3::Y * 0.137),
            (
                Eat,
                "clif-bar-chocolate-chip",
                adventure,
                Vec3::X * side * 0.066,
            ),
            (Eat, "maurten-gel-100", adventure, Vec3::Y * 0.066),
            (Cup, "", Outfit::trail_vest(), Vec3::new(0., 0.058, -0.043)),
        ] {
            let action = StorageAction {
                gesture,
                id,
                hand: Some(hand),
                ..sip()
            };
            let mut first = None;
            for t in [0.45, 0.54, 0.60] {
                let (mouth, joints) = sample(
                    &rig,
                    &mut wardrobe,
                    look,
                    Handling::from_event((action, t)),
                    t * 1.5,
                );
                let item = joints[ITEM];
                let palm =
                    joints[wardrobe.hands[hand]].transform_point3(Rig::grip_anchor(hand == 0));
                assert!(item.w_axis.truncate().distance(palm) < 0.001);
                let distance = item.transform_point3(tip).distance(mouth);
                assert!(distance < 0.003, "{action:?} {t}: {distance}");
                if t == 0.45 {
                    first = Some(item.y_axis);
                }
                if t == 0.54 && gesture == Drink {
                    assert!(item.y_axis.distance(first.unwrap()) > 0.20);
                }
            }
        }
    }
}

#[test]
fn the_hose_reaches_the_lips_without_releasing_either_pole() {
    let rig = rig();
    let mut wardrobe = model();
    let look = Outfit::race(true, true, 0);
    let action = StorageAction {
        id: "hydrapak-contour-2l",
        hand: None,
        slot: "hose",
        source: "hose",
        ..sip()
    };
    let (mouth, joints) = sample(
        &rig,
        &mut wardrobe,
        look,
        Handling::from_event((action, 0.5)),
        0.37,
    );
    let before = rig.skin_matrices(&rig.blend(target_weights(3.67, 0.), [0.37; 4]));
    for hand in wardrobe.hands {
        assert_eq!(joints[hand].to_cols_array(), before[hand]);
    }
    assert!(joints[ITEM].transform_point3(Vec3::Y).distance(mouth) < 0.001);
}

#[test]
fn the_runner_can_drink_from_an_open_pack_after_reloading() {
    let rig = rig();
    let mut wardrobe = model();
    let mut run = run();
    let mut pack = Pack::default();
    change(&mut pack, &mut run, "buy", "sac-rando-20", "worn");
    change(&mut pack, &mut run, "buy", FLASK, "bag");
    change(&mut pack, &mut run, "fill", "", "");
    pack.apply(
        &mut run,
        &mut 0,
        None,
        false,
        &json!({"op":"drink","id":FLASK}),
    )
    .unwrap();
    let action = pack.access_action().unwrap();
    for _ in 0..action.total / 2 {
        pack.tick(&mut run);
    }
    let motion = StorageClock::default().sample(&pack).unwrap();
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let (mouth, joints) = sample(&rig, &mut wardrobe, look, motion, 0.);
    assert_ne!(joints[FLAP], joints[BAG]);
    let distance = joints[ITEM]
        .transform_point3(Vec3::Y * 0.121)
        .distance(mouth);
    assert!(distance < 0.003, "{action:?} {distance}");
}

#[test]
fn the_dose_is_held_above_the_selected_bottle_in_the_opposite_hand() {
    let rig = rig();
    let mut wardrobe = model();
    let mut run = run();
    let mut pack = Pack::default();
    change(&mut pack, &mut run, "buy", "salomon-adv-skin-5", "worn");
    change(&mut pack, &mut run, "buy", FLASK, "pocket");
    change(&mut pack, &mut run, "fill", "", "");
    let action = StorageAction {
        gesture: Mix,
        id: "maurten-drink-mix-160",
        hand: Some(1),
        slot: "shortleft",
        source: "shortleft",
        consuming: false,
        ..sip()
    };
    let mut motion = Handling::from_event((action, 0.5));
    motion.resolve_mix(&pack, &run);
    let mut look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    motion.prepare(&mut look);
    assert_eq!(look.handling.unwrap().second.id, FLASK);
    let (_, joints) = sample(&rig, &mut wardrobe, look, motion, 0.);
    let dose = joints[ITEM].w_axis.truncate();
    let bottle = joints[LEFT].w_axis.truncate();
    assert!(dose.y > bottle.y + 0.15);
    assert!(
        bottle.distance(joints[wardrobe.hands[0]].transform_point3(Rig::grip_anchor(true))) < 0.001
    );
    assert!(
        dose.distance(joints[wardrobe.hands[1]].transform_point3(Rig::grip_anchor(false))) < 0.001
    );
}

#[test]
fn the_hand_follows_the_bar_between_the_pack_and_the_short_pocket() {
    let rig = rig();
    let mut wardrobe = model();
    let mut run = run();
    let mut pack = Pack::default();
    let id = "clif-bar-chocolate-chip";
    change(&mut pack, &mut run, "buy", "sac-rando-20", "worn");
    change(&mut pack, &mut run, "buy", "short-trail", "worn");
    change(&mut pack, &mut run, "buy", id, "bag");
    let pelvis = rig.names.iter().position(|n| n == "pelvis").unwrap();
    for slot in ["shortleft", "bag"] {
        pack.apply(
            &mut run,
            &mut 0,
            None,
            false,
            &json!({"op":"move","id":id,"slot":slot}),
        )
        .unwrap();
        let action = pack.access_action().unwrap();
        let until = if action.stowing {
            action.handling + 1
        } else {
            action.total - action.handling - 1
        };
        for _ in 0..until {
            pack.tick(&mut run);
        }
        let motion = StorageClock::default().sample(&pack).unwrap();
        let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
        let (_, joints) = sample(&rig, &mut wardrobe, look, motion, 0.);
        let at = joints[pelvis].transform_point3(Vec3::new(0.187, 0.927, 0.046));
        let distance = at.distance(joints[ITEM].w_axis.truncate());
        assert!(distance < 0.035, "{action:?} {distance}");
        for _ in 0..pack.busy_s() {
            pack.tick(&mut run);
        }
    }
}

#[test]
fn public_gestures_keep_the_lip_contact_and_do_not_export_the_private_inventory() {
    let mut run = run();
    let mut pack = Pack::default();
    let flask = "hydrapak-softflask-speed-500";
    change(&mut pack, &mut run, "buy", "salomon-adv-skin-5", "worn");
    change(&mut pack, &mut run, "buy", flask, "pocket");
    change(&mut pack, &mut run, "buy", "clif-bar-chocolate-chip", "bag");
    let mut clock = StorageClock::default();
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let public = Outfit::remote_look(&look.public_look()).unwrap();
    assert!(clock.public_handling(&pack, &run, look, false).is_none());
    let mut wardrobe = model();
    let rig = rig();
    let cmd = json!({"op":"drink","id":flask});
    clock.start(Some(pack.quick_action(&cmd).unwrap()));
    let mut wire = clock.public_handling(&pack, &run, look, false).unwrap();
    assert_eq!(wire, json!([1, 1, 1, 0, 5, 0, 5, 0, 0, 0, 0, 0, 0]));
    wire[10] = json!(510);
    let sip = RemoteHandling::update(None, &wire, public, 1, 0.)
        .unwrap()
        .sample(0.)
        .unwrap();
    let mut dressed = public;
    sip.prepare(&mut dressed);
    assert_eq!(dressed.handling.unwrap().item.id, flask);
    let (mouth, joints) = sample(&rig, &mut wardrobe, public, sip, 0.3);
    assert!(mouth.distance(joints[ITEM].transform_point3(Vec3::Y * 0.121)) < 0.003);

    let cmd = json!({"op":"eat","id":"clif-bar-chocolate-chip"});
    pack.apply(&mut run, &mut 0, None, false, &cmd).unwrap();
    clock.start(None);
    for _ in 0..6 {
        pack.tick(&mut run);
    }
    let before = json!(pack);
    let wire = clock.public_handling(&pack, &run, look, true).unwrap();
    assert_eq!(wire, json!([2, 2, 2, 1, 1, 0, 1, 0, 12, 4, 500, 1, 0]));
    let chew = RemoteHandling::update(None, &wire, public, 2, 0.)
        .unwrap()
        .sample(2.)
        .unwrap();
    let (mouth, joints) = sample(&rig, &mut wardrobe, public, chew, 0.3);
    assert!(mouth.distance(joints[ITEM].transform_point3(-Vec3::X * 0.066)) < 0.003);
    assert_eq!(json!(pack), before);
}

#[test]
fn successive_sips_and_snacks_finish_in_order_without_replaying_commands() {
    let run = run();
    let pack = Pack::default();
    let mut clock = StorageClock::default();
    let mut acc = Default::default();
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    clock.start(Some(sip()));
    clock.start(Some(StorageAction {
        gesture: Eat,
        id: "maurten-gel-100",
        ..sip()
    }));
    let mut observed = vec![];
    for _ in 0..250 {
        let Some(pose) = clock.public_handling(&pack, &run, look, false) else {
            break;
        };
        let key = (pose[0].as_u64().unwrap(), pose[1].as_u64().unwrap());
        if observed.last() != Some(&key) {
            observed.push(key);
        }
        clock.advance(pyren3d_terrain::aventure::frame(&mut acc, 1. / 60.));
    }
    assert_eq!(observed, [(1, 1), (2, 2)]);
    assert!(clock.sample(&pack).is_none());
    clock.start(Some(sip()));
    clock.start(Some(sip()));
    clock.start(None);
    assert!(clock.sample(&pack).is_none());
}

#[test]
fn snack_then_drink_shares_the_opening_without_sharing_private_contents_or_ticks() {
    let mut run = run();
    let mut pack = Pack::default();
    change(&mut pack, &mut run, "buy", "salomon-adv-skin-5", "worn");
    change(&mut pack, &mut run, "buy", FLASK, "bag");
    change(&mut pack, &mut run, "fill", "", "");
    let bar = "clif-bar-chocolate-chip";
    change(&mut pack, &mut run, "buy", bar, "bag");
    let mut clock = StorageClock::default();
    let rig = rig();
    let mut wardrobe = model();
    let look = Outfit::adventure(&run.rt, false, OUTFIT, &pack);
    let public = Outfit::remote_look(&look.public_look()).unwrap();
    pack.apply(&mut run, &mut 0, None, false, &json!({"op":"eat","id":bar}))
        .unwrap();
    let eat = pack.access_action().unwrap();
    clock.access(eat, false, Some("bag"));
    assert!(clock.sequence_label(eat.total).is_none());
    assert!(clock.sequence_label(1).is_some());
    for _ in 0..eat.total {
        assert_eq!(pack.count(bar), 1);
        pack.tick(&mut run);
    }
    clock.finish_access();
    assert_eq!(pack.count(bar), 0);
    let held = clock.sample(&pack).unwrap();
    let (_, before) = sample(&rig, &mut wardrobe, look, held, 0.);
    assert_ne!(before[BAG], before[FLAP]);
    let packet = clock.public_handling(&pack, &run, look, false).unwrap();
    assert_eq!(packet[13], 6);
    assert!(!packet.to_string().contains(FLASK));
    let remote = RemoteHandling::update(None, &packet, public, 1, 0.).unwrap();
    assert_eq!(remote.sample(0.35).unwrap().sound()["zip"], 1.);
    assert!(remote.sample(3.).is_none());
    pack.apply(
        &mut run,
        &mut 0,
        None,
        false,
        &json!({"op":"drink","id":FLASK}),
    )
    .unwrap();
    let drink = pack.access_action().unwrap();
    clock.access(drink, true, None);
    assert_eq!(pack.busy_s(), drink.total);
    assert!(clock.sequence_label(drink.total).is_some());
    assert!(clock.sequence_label(1).is_none());
    let motion = clock.sample(&pack).unwrap();
    assert_eq!(motion.sound()["drop"], false);
    assert_eq!(motion.sound()["zip"], 1.);
    let (_, after) = sample(&rig, &mut wardrobe, look, motion, 0.);
    for joint in [BAG, FLAP, STRAPS, wardrobe.hands[0], wardrobe.hands[1]] {
        assert_eq!(before[joint], after[joint]);
    }
    for _ in 0..drink.total / 2 {
        pack.tick(&mut run);
    }
    let (mouth, joints) = sample(&rig, &mut wardrobe, look, clock.sample(&pack).unwrap(), 0.);
    assert!(mouth.distance(joints[ITEM].transform_point3(Vec3::Y * 0.121)) < 0.003);
    for _ in 0..pack.busy_s() {
        pack.tick(&mut run);
    }
    clock.finish_access();
    assert!(clock.sample(&pack).is_none());
}

#[test]
fn a_missing_follow_up_releases_the_pack_without_retrying_or_changing_the_save() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut clock = StorageClock::default();
    let mut acc = Default::default();
    change(&mut pack, &mut run, "buy", "salomon-adv-skin-5", "worn");
    let bar = "clif-bar-chocolate-chip";
    change(&mut pack, &mut run, "buy", bar, "bag");
    pack.apply(&mut run, &mut 0, None, false, &json!({"op":"eat","id":bar}))
        .unwrap();
    let access = pack.access_action().unwrap();
    clock.access(access, true, Some("rear"));
    // A forged 'previous' flag cannot start from an open bag.
    assert!(clock.sequence_label(access.total).is_none());
    for _ in 0..access.total {
        pack.tick(&mut run);
    }
    clock.finish_access();
    let saved = json!(pack);
    let pose = clock.sample(&pack).unwrap();
    assert_eq!(pose.sound()["zip"], 0.);
    let start = pose.camera(Vec3::ZERO, 0., 1.).unwrap().0;
    for _ in 0..63 {
        clock.advance(pyren3d_terrain::aventure::frame(&mut acc, 1. / 60.));
    }
    let end = clock
        .sample(&pack)
        .unwrap()
        .camera(Vec3::ZERO, 0., 1.)
        .unwrap()
        .0;
    assert!(end.y > start.y);
    for _ in 0..35 {
        clock.advance(pyren3d_terrain::aventure::frame(&mut acc, 1. / 60.));
    }
    assert!(clock.sample(&pack).is_none());
    assert_eq!(json!(pack), saved);
}

#[test]
fn the_sip_follows_the_enlarged_face_and_a_bite_opens_the_lips() {
    let rig = rig();
    let mut wardrobe = model();
    let mut look = Outfit::adventure(&run().rt, false, OUTFIT, &Pack::default());
    look.diorama = true;
    let drink = Handling::from_event((sip(), 0.53));
    let (ordinary, joints) = sample(&rig, &mut wardrobe, look, drink, 0.37);
    let centre = look.on_head(portrait::MOUTH);
    let lips = joints[portrait::LIPS as usize];
    let nozzle = joints[ITEM].transform_point3(Vec3::Y * 0.121);
    assert!(ordinary.distance(nozzle) > 0.03);
    assert!(nozzle.distance(lips.transform_point3(centre)) < 0.005);
    assert!(lips.x_axis.length() < 0.6);
    let bar = StorageAction {
        gesture: Eat,
        id: "clif-bar-chocolate-chip",
        ..sip()
    };
    let opening = |t| {
        let mut model = model();
        let (_, joints) = sample(&rig, &mut model, look, Handling::from_event((bar, t)), 0.3);
        joints[portrait::LIPS as usize].y_axis.length()
    };
    assert!(opening(0.45) > opening(0.53) + 0.4);
    assert!((opening(0.99) - 1.).abs() < 1e-5);
}
