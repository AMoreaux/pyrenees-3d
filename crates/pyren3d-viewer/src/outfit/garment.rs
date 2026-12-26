//! Clothing boundaries in the undeformed runner, in metres. The material
//! follows each triangle through skinning, even when a knee folds over the
//! waist. The fourth components carry trim, sleeve and hem respectively.
use super::*;

impl Outfit {
    pub(super) fn course_outer(&self) -> (Color, f32) {
        use TypeCouche::*;
        match self.top {
            Some(_) if self.waterproof => (YELLOW, 0.012),
            Some(MaillotCourt) => (MINT, 0.002),
            Some(MaillotLong) => (BLUE, 0.004),
            Some(Polaire) => (TEAL, 0.012),
            Some(Veste) => (LIME, 0.008),
            Some(VesteIsolante) => (RED, 0.023),
            _ => (VIOLET, 0.006),
        }
    }

    pub(crate) fn garment(&self) -> [Color; 3] {
        use TypeCouche::*;
        let [skin, mut top, bottom] = if let Some(a) = &self.adventure {
            a.garment_palette(self)
        } else {
            // Match the quantised colours of the original runner.glb.
            let skin = [149. / 255., 82. / 255., 50. / 255., 1.];
            let (mut bottom, hem) = match self.bottom {
                Some(Pantalon) => (SLATE, 0.18),
                Some(Collant) => (INK, 0.18),
                Some(Short) => (TEAL, 0.69),
                _ => ([6. / 255., 9. / 255., 13. / 255., 0.], 0.70),
            };
            bottom[3] = hem;
            [skin, self.course_outer().0, bottom]
        };
        // Negative length selects the dynamic replay or bib colour. Zero
        // leaves the arms bare and uses the starter outfit in Adventure.
        top[3] = match self.top {
            None if self.adventure.is_none() => -0.398,
            None => 0.,
            Some(MaillotCourt) => 0.398,
            Some(_) => 0.719,
        };
        [skin, top, bottom]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pyren3d_terrain::aventure::pack::Pack;
    use serde_json::json;

    #[test]
    fn course_shirt_mask_is_independent_of_fabric_and_leg_length() {
        let mut look = Outfit::trail_vest();
        let [skin, tee, shorts] = look.garment();
        assert_eq!(tee[3], -0.398);
        assert_eq!(shorts[3], 0.70);
        look.top = Some(TypeCouche::MaillotCourt);
        let [same, short, _] = look.garment();
        assert_eq!(same, skin);
        assert_eq!(short[3], -tee[3]);
        assert_eq!(short[..3], MINT[..3]);
        look.top = Some(TypeCouche::Veste);
        look.bottom = Some(TypeCouche::Pantalon);
        let [_, long, trousers] = look.garment();
        assert!(long[3] > short[3]);
        assert_eq!(trousers[3], 0.18);
    }

    #[test]
    fn adventure_matches_the_actual_hem_and_avatar_for_both_players() {
        let rt = pyren3d_terrain::aventure::start(
            [0., 0., 1800.],
            1_798_675_200.,
            pyren3d_terrain::sortie::sim::SimWeather::None,
        )
        .rt;
        let pack = Pack::default();
        for female in [0, 1] {
            let look = Outfit::adventure(&rt, false, [female, 3, 0, 0, 0, 4, 0], &pack);
            let [skin, top, briefs] = look.garment();
            assert_eq!(top[3], 0.);
            assert_eq!(
                &top[..3],
                if female == 1 {
                    &briefs[..3]
                } else {
                    &skin[..3]
                }
            );
            assert_eq!(briefs[3], 0.81);
            let mut wire = look.public_look();
            for (id, hem) in [
                ("short-trail", 0.71),
                ("short-double", 0.66),
                ("short-thermique", 0.61),
            ] {
                wire["shorts"] = json!(id);
                let remote = Outfit::remote_look(&wire).unwrap().garment();
                assert_eq!(remote[0], skin);
                assert_eq!(remote[1], top);
                assert_eq!(remote[2][3], hem);
            }
        }
    }
}
