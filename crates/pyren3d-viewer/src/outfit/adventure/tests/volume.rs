use super::*;
use pyren3d_terrain::aventure::pack::{StorageAction, StorageGesture};

const FLASK: &str = "salomon-soft-flask-500-42";

fn local(run: &Sortie, pack: &Pack) -> Outfit {
    let mut look = Outfit::adventure(&run.rt, false, OUTFIT, pack);
    look.apply_load(&run.rt, Some(pack));
    look
}

#[test]
fn soft_flask_keeps_its_neck_and_shape_from_the_pocket_to_the_palm() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    change(&mut pack, &mut run, "buy", "salomon-adv-skin-5", "worn");
    change(&mut pack, &mut run, "buy", FLASK, "pocket");
    let empty = local(&run, &pack);
    let flat = redraw(&mut model, empty);
    change(&mut pack, &mut run, "fill", "", "");
    let full = local(&run, &pack);
    let round = redraw(&mut model, full);
    assert_eq!(round.indices, flat.indices);
    assert_ne!(round.normals, flat.normals);
    assert_eq!(full.public_look(), empty.public_look());
    assert_eq!(full.load.bag, empty.load.bag);
    let anchor = full.adventure.unwrap().flask_anchor(1.);
    let mut compressed = 0;
    for (p, q) in round.positions.iter().zip(&flat.positions) {
        if p != q {
            assert_eq!(p[..2], q[..2]);
            assert!(p[0] > 0. && p[1] < anchor.y + 0.036 && p[2] > 0.);
            assert!((p[2] - anchor.z).abs() >= (q[2] - anchor.z).abs());
            compressed += 1;
        }
    }
    assert!(compressed > 48);

    let drink = pack
        .quick_action(&serde_json::json!({"op":"drink","id":FLASK}))
        .unwrap();
    change(&mut pack, &mut run, "drink", FLASK, "");
    let mut sip = local(&run, &pack);
    assert_ne!(sip.load, empty.load);
    assert_ne!(sip.load, full.load);
    Handling::from_event((drink, 0.5)).prepare(&mut sip);
    sip.apply_load(&run.rt, Some(&pack));
    assert_eq!(sip.load.props[0], sip.load.pockets[0]);
    change(&mut pack, &mut run, "move", FLASK, "hand");
    let hand = local(&run, &pack);
    assert_eq!(hand.load.hands[0], sip.load.props[0]);
}

#[test]
fn reservoir_moves_the_rear_panel_locally_without_freeing_inventory_space() {
    let mut run = run();
    let mut pack = Pack::default();
    let mut model = model();
    change(&mut pack, &mut run, "buy", "salomon-adv-skin-5", "worn");
    change(&mut pack, &mut run, "buy", "hydrapak-contour-2l", "hose");
    change(&mut pack, &mut run, "buy", "quechua-ecozen-100-800", "bag");
    assert_eq!(pack.soft_flask_ml("quechua-ecozen-100-800"), None);
    assert_eq!(pack.packed_volume_ml(), 800);
    let empty = local(&run, &pack);
    let small = redraw(&mut model, empty);
    let reserved = pack.view(&run, None, false)["usedMl"].clone();
    change(&mut pack, &mut run, "fill", "", "");
    let full = local(&run, &pack);
    let large = redraw(&mut model, full);
    assert_eq!(pack.packed_volume_ml(), 2800);
    assert_eq!(reserved, 2800);
    assert_eq!(pack.view(&run, None, false)["usedMl"], reserved);
    assert_eq!(full.public_look(), empty.public_look());
    assert_eq!(
        Outfit::remote_look(&full.public_look()).unwrap().load,
        Load::default()
    );
    assert_eq!(small.indices, large.indices);
    assert!(small
        .positions
        .iter()
        .zip(&large.positions)
        .any(|(a, b)| b[2] < a[2] - 0.005));
    for (a, b) in small.positions.iter().zip(&large.positions) {
        assert_eq!(a[..2], b[..2]);
        if a[2] >= 0. {
            assert_eq!(a, b);
        }
    }
}

#[test]
fn open_flap_stays_attached_on_both_pack_sizes_even_when_empty() {
    let wardrobe = model();
    for (bag, slot) in [("salomon-adv-skin-5", "rear"), ("sac-expedition-50", "bag")] {
        let mut run = run();
        let mut pack = Pack::default();
        change(&mut pack, &mut run, "buy", bag, "worn");
        change(&mut pack, &mut run, "buy", FLASK, slot);
        change(&mut pack, &mut run, "fill", "", "");
        pack.apply(
            &mut run,
            &mut 0,
            None,
            false,
            &serde_json::json!({"op":"drink","id":FLASK}),
        )
        .unwrap();
        for _ in 0..pack.busy_s() / 2 {
            pack.tick(&mut run);
        }
        let motion = StorageClock::default().sample(&pack).unwrap();
        let mut look = local(&run, &pack);
        motion.prepare(&mut look);
        let bag = look.adventure.unwrap().bag;
        let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
        for fold in [look.load.bag, Compression::default()] {
            look.load.bag = fold;
            motion.equipment(&wardrobe, look, &mut joints, |_, _| 0.);
            let fixed = Mat4::from_cols_array(&joints[BAG]);
            let moving = Mat4::from_cols_array(&joints[FLAP]);
            let pivot = if slot == "rear" {
                Vec3::new(0., 1.164, bag.rear(fold) - 0.01)
            } else {
                Vec3::new(0., bag.top() - 0.077, bag.lid_z() + 0.87 * bag.depth(fold))
            };
            assert_ne!(moving, fixed);
            assert!(
                moving
                    .transform_point3(pivot)
                    .distance(fixed.transform_point3(pivot))
                    < 0.0001
            );
        }
    }
}

#[test]
fn course_flasks_follow_individual_units_and_use_discrete_cache_keys() {
    let mut run = run();
    let sac = Sac::from_local_json(r#"{"version":1,"articles":[],"contenants":[{"nom":"Flasques","contenance_l":0.5,"quantite":2},{"nom":"Poche","contenance_l":2.0,"quantite":1}],"rappel_actif":true,"duree_prevue_h":null,"vetements":[]}"#).unwrap();
    run.rt.hydration.as_mut().unwrap().load(&sac.contenants);
    let mut look = Outfit::current(&run.rt, false);
    look.apply_load(&run.rt, None);
    let mut model = model();
    let mut joints = [Mat4::IDENTITY.to_cols_array(); JOINTS];
    let full = model.update(look, &mut joints, |_, _| 0.).unwrap();
    let first = look;
    run.rt.hydration.as_mut().unwrap().stock[0].units[0] = 0.499;
    look.apply_load(&run.rt, None);
    assert_eq!(look, first);
    assert!(model.update(look, &mut joints, |_, _| 0.).is_none());
    run.rt.hydration.as_mut().unwrap().stock[0].units[0] = 0.05;
    look.apply_load(&run.rt, None);
    let low = model.update(look, &mut joints, |_, _| 0.).unwrap();
    assert_eq!(low.indices, full.indices);
    assert!(low.normals.iter().flatten().all(|n| n.is_finite()));
    assert_eq!(look.load.pockets[0], Compression::default());
    assert_ne!(look.load.pockets[1], Compression::default());
    assert_ne!(full.positions, low.positions);
    for (a, b) in full.positions.iter().zip(&low.positions) {
        if a != b {
            assert_eq!(a[..2], b[..2]);
            assert!(a[0] < 0. && a[2] > 0. && a[1] < 1.38);
        }
    }
    let action = StorageAction {
        gesture: StorageGesture::Drink,
        id: FLASK,
        slot: "flaskright",
        source: "flaskright",
        target: "",
        hand: Some(1),
        consuming: true,
        stowing: false,
        total: 0,
        handling: 0,
    };
    Handling::from_event((action, 0.5)).prepare(&mut look);
    look.apply_load(&run.rt, None);
    assert_eq!(look.load.props[0], look.load.pockets[1]);
    run.rt.hydration.as_mut().unwrap().stock[1].units[0] = 0.;
    look.apply_load(&run.rt, None);
    assert_ne!(look.load.bag, first.load.bag);
}
