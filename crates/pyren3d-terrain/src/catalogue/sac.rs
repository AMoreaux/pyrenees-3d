//! An entry copied into the Sac (D38-2) and the drawer's counters (D38-6).
//!
//! Mapping (the engine reads the copy only, US-28 / 29 / 31 / 34):
//! * `alimentation` → [`Article`]: name, carbohydrates per portion, mass;
//!   type `glucose_fructose` → glucose + fructose, `glucose_seul` and
//!   `non_precise` → glucose only (D38-11, the 60 g/h cap); the ratio,
//!   sodium, caffeine and the dilution of a drink are shown only (D38-17:
//!   the carbohydrates are taken at the intake, the water of the dilution
//!   is the containers' — a simplification, nothing more is modelled);
//! * `hydratation` → [`Contenant`]: capacity `volume_ml / 1000`, empty mass
//!   `masse_g`, full at the start, `filtre` for a filtering flask or a
//!   filter (decision 38.1 A);
//! * `vetement` → [`Couche`]: ISO 9920 type, mass, waterproof, windproof,
//!   clo `None` (the type's, D38-10) or the product's clo with its origin;
//! * `alpinisme` → the US-34 row of its type (crampons, piolet, bâtons):
//!   carried, mass, name and usages (an item counts on its usages only;
//!   the bâtons stay mass only, PO 34.1 A).
//!
//! Counters: « + » adds one unit (one portion, one container, one more
//! layer), « − » removes one; at 0 the line leaves the Sac and the removal
//! can be undone for 5 s. Caps 99 (food) and 9 (others, designer
//! hypothesis), within the Sac's own limits; a US-34 row holds one item
//! (its counter stops at 1).

use super::copie::{Copie, Statut};
use super::{Catalogue, Categorie, Entree};
use crate::physio::hydratation::{self, Contenant};
use crate::physio::materiel::{Item, ItemSac, MaterielSac, Usages};
use crate::physio::sac::{Article, Sac};
use crate::physio::thermique::{self, Couche, TypeCouche};

pub const ERR_CAP: &str = "Plafond atteint pour cet article.";
pub const ERR_UNUSABLE: &str = "Valeurs incomplètes : utilisez « Personnalisé ».";

impl Entree {
    /// The copy metadata at `revision`.
    pub fn copie(&self, revision: &str) -> Copie {
        Copie::catalogue(
            &self.id,
            revision,
            if self.verifie() {
                Statut::Verifie
            } else {
                Statut::AVerifier
            },
        )
    }

    /// One portion (US-28 article), quantity 1.
    pub fn to_article(&self, revision: &str) -> Option<Article> {
        let b = self.alimentation.as_ref()?;
        let a = Article {
            nom: self.nom_copie(),
            glucides_g_par_portion: b.glucides_g,
            kind: b.type_glucides.kind(),
            masse_g_par_portion: self.masse_g,
            quantite: 1,
            copie: self.copie(revision),
        };
        a.is_valid().then_some(a)
    }

    /// One container (US-29), full at the start.
    pub fn to_contenant(&self, revision: &str) -> Option<Contenant> {
        let b = self.hydratation.as_ref()?;
        let c = Contenant {
            nom: self.nom_copie(),
            contenance_l: b.volume_ml / 1_000.0,
            quantite: 1,
            masse_vide_g: Some(self.masse_g),
            plein_au_depart: true,
            filtre: b.filtre(),
            copie: self.copie(revision),
        };
        c.is_valid().then_some(c)
    }

    /// One layer (US-31), worn at the start.
    pub fn to_couche(&self, revision: &str) -> Option<Couche> {
        let b = self.vetement.as_ref()?;
        let c = Couche {
            nom: self.nom_copie(),
            type_couche: TypeCouche::parse(&b.type_iso9920)?,
            masse_g: self.masse_g,
            impermeable: b.impermeable,
            // D38-10: a product clo only with its origin.
            clo: b.clo.filter(|_| b.clo_origine.is_some()),
            portee_au_depart: true,
            coupe_vent: b.coupe_vent,
            copie: self.copie(revision),
        };
        c.is_valid().then_some(c)
    }

    /// The US-34 row it fills.
    pub fn item(&self) -> Option<Item> {
        Item::from_key(&self.alpinisme.as_ref()?.type_materiel)
    }

    pub fn usages(&self) -> Option<Usages> {
        self.alpinisme
            .as_ref()
            .map(|b| Usages::from_keys(&b.usages))
    }

    /// The US-34 row, carried, with the product's mass and usages.
    pub fn to_item_sac(&self, revision: &str) -> Option<(Item, ItemSac)> {
        let item = self.item()?;
        let kg = self.masse_g / 1_000.0;
        crate::physio::materiel::parse_mass_kg(&format!("{kg}")).ok()?;
        Some((
            item,
            ItemSac {
                emporte: true,
                masse_kg: kg,
                nom: Some(self.nom_copie()),
                usages: self.usages(),
                copie: self.copie(revision),
            },
        ))
    }

    /// The copy can be made (values within the Sac's limits).
    pub fn copiable(&self) -> bool {
        match self.categorie {
            Categorie::Alimentation => self.to_article("").is_some(),
            Categorie::Hydratation => self.to_contenant("").is_some(),
            Categorie::Vetement => self.to_couche("").is_some(),
            Categorie::Alpinisme => self.to_item_sac("").is_some(),
        }
    }
}

// ---------------------------------------------------------------------------
// The lines of the Sac

/// A line of the Sac that can be a copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ligne {
    Article(usize),
    Contenant(usize),
    Couche(usize),
    Materiel(Item),
}

impl Ligne {
    /// `a:3`, `w:1`, `v:0`, `m:crampons` (the markup's placeholders and
    /// the actions' values).
    pub fn key(self) -> String {
        match self {
            Ligne::Article(i) => format!("a:{i}"),
            Ligne::Contenant(i) => format!("w:{i}"),
            Ligne::Couche(i) => format!("v:{i}"),
            Ligne::Materiel(it) => format!("m:{}", it.key()),
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        let (k, v) = key.split_once(':')?;
        match k {
            "a" => v.parse().ok().map(Ligne::Article),
            "w" => v.parse().ok().map(Ligne::Contenant),
            "v" => v.parse().ok().map(Ligne::Couche),
            "m" => Item::from_key(v).map(Ligne::Materiel),
            _ => None,
        }
    }
}

/// The copy metadata of a line.
pub fn copie_of<'a>(sac: &'a Sac, mat: &'a MaterielSac, l: Ligne) -> Option<&'a Copie> {
    match l {
        Ligne::Article(i) => sac.articles.get(i).map(|a| &a.copie),
        Ligne::Contenant(i) => sac.contenants.get(i).map(|c| &c.copie),
        Ligne::Couche(i) => sac.vetements.get(i).map(|c| &c.copie),
        Ligne::Materiel(it) => mat.get(it).emporte.then_some(&mat.get(it).copie),
    }
}

/// Every line of the Sac, in the order of the columns.
pub fn lignes(sac: &Sac, mat: &MaterielSac) -> Vec<Ligne> {
    let mut v: Vec<Ligne> = (0..sac.articles.len()).map(Ligne::Article).collect();
    v.extend((0..sac.contenants.len()).map(Ligne::Contenant));
    v.extend((0..sac.vetements.len()).map(Ligne::Couche));
    v.extend(
        Item::ALL
            .into_iter()
            .filter(|i| mat.carried(*i))
            .map(Ligne::Materiel),
    );
    v
}

/// The line holds the values entry `e` would copy (name and values; the
/// quantity, « plein » and « portée » are the user's).
pub fn same_values(sac: &Sac, mat: &MaterielSac, l: Ligne, e: &Entree) -> bool {
    match l {
        Ligne::Article(i) => match (sac.articles.get(i), e.to_article("")) {
            (Some(a), Some(n)) => {
                a.nom == n.nom
                    && a.glucides_g_par_portion == n.glucides_g_par_portion
                    && a.kind == n.kind
                    && a.masse_g_par_portion == n.masse_g_par_portion
            }
            _ => false,
        },
        Ligne::Contenant(i) => match (sac.contenants.get(i), e.to_contenant("")) {
            (Some(c), Some(n)) => {
                c.nom == n.nom
                    && c.contenance_l == n.contenance_l
                    && c.masse_vide_g == n.masse_vide_g
                    && c.filtre == n.filtre
            }
            _ => false,
        },
        Ligne::Couche(i) => match (sac.vetements.get(i), e.to_couche("")) {
            (Some(c), Some(n)) => {
                c.nom == n.nom
                    && c.type_couche == n.type_couche
                    && c.masse_g == n.masse_g
                    && c.impermeable == n.impermeable
                    && c.clo == n.clo
                    && c.coupe_vent == n.coupe_vent
            }
            _ => false,
        },
        Ligne::Materiel(it) => match e.to_item_sac("") {
            Some((ni, n)) if ni == it => {
                let r = mat.get(it);
                r.nom == n.nom && r.masse_kg == n.masse_kg && r.usages == n.usages
            }
            _ => false,
        },
    }
}

/// What a line of the Sac shows about its origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etat {
    /// Typed (cyan pill « Personnalisé »).
    Personnalise,
    /// An unchanged copy.
    Copie,
    /// A copy the user changed (« modifié »).
    Modifie,
    /// The entry's values changed in a newer revision: « Valeurs mises à
    /// jour dans le catalogue · Appliquer · Garder » (state « Prête » only).
    MiseAJour,
    /// The entry is retired: « retiré du catalogue ».
    Retire,
}

/// The state of line `l` against the loaded catalogue (`None`: not loaded,
/// no proposal).
pub fn etat(sac: &Sac, mat: &MaterielSac, l: Ligne, cat: Option<&Catalogue>) -> Etat {
    let Some(c) = copie_of(sac, mat, l) else {
        return Etat::Personnalise;
    };
    let Some(id) = c.id() else {
        return Etat::Personnalise;
    };
    let Some(cat) = cat else {
        return if c.modifie {
            Etat::Modifie
        } else {
            Etat::Copie
        };
    };
    match cat.get(id) {
        None => Etat::Retire,
        Some(e) if e.retire => Etat::Retire,
        Some(_) if c.modifie => Etat::Modifie,
        Some(e) => {
            let older = c
                .reference
                .as_ref()
                .is_some_and(|r| r.revision != cat.revision);
            if older && !same_values(sac, mat, l, e) {
                Etat::MiseAJour
            } else {
                Etat::Copie
            }
        }
    }
}

/// « Appliquer »: the entry's current values replace the copy's (the
/// quantity, « plein » and « portée » are kept). `false` if nothing done.
pub fn appliquer(sac: &mut Sac, mat: &mut MaterielSac, l: Ligne, cat: &Catalogue) -> bool {
    let Some(e) = copie_of(sac, mat, l)
        .and_then(|c| c.id())
        .and_then(|id| cat.get(id))
        .filter(|e| !e.retire)
        .cloned()
    else {
        return false;
    };
    let rev = cat.revision.as_str();
    match l {
        Ligne::Article(i) => match (sac.articles.get_mut(i), e.to_article(rev)) {
            (Some(a), Some(n)) => {
                *a = Article {
                    quantite: a.quantite,
                    ..n
                };
                true
            }
            _ => false,
        },
        Ligne::Contenant(i) => match (sac.contenants.get_mut(i), e.to_contenant(rev)) {
            (Some(c), Some(n)) => {
                *c = Contenant {
                    quantite: c.quantite,
                    plein_au_depart: c.plein_au_depart,
                    ..n
                };
                true
            }
            _ => false,
        },
        Ligne::Couche(i) => match (sac.vetements.get_mut(i), e.to_couche(rev)) {
            (Some(c), Some(n)) => {
                *c = Couche {
                    portee_au_depart: c.portee_au_depart,
                    ..n
                };
                true
            }
            _ => false,
        },
        Ligne::Materiel(it) => match e.to_item_sac(rev) {
            Some((ni, n)) if ni == it => {
                *mat.get_mut(it) = n;
                true
            }
            _ => false,
        },
    }
}

/// « Garder »: the copy keeps its values and acknowledges the revision (no
/// more proposal until the next one).
pub fn garder(sac: &mut Sac, mat: &mut MaterielSac, l: Ligne, revision: &str) -> bool {
    let c = match l {
        Ligne::Article(i) => sac.articles.get_mut(i).map(|a| &mut a.copie),
        Ligne::Contenant(i) => sac.contenants.get_mut(i).map(|c| &mut c.copie),
        Ligne::Couche(i) => sac.vetements.get_mut(i).map(|c| &mut c.copie),
        Ligne::Materiel(it) => Some(&mut mat.get_mut(it).copie),
    };
    match c.and_then(|c| c.reference.as_mut()) {
        Some(r) => {
            r.revision = revision.to_string();
            true
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Counters « − n + »

/// Units of entry `e` in the Sac (its unmodified copies).
pub fn count(sac: &Sac, mat: &MaterielSac, e: &Entree) -> u32 {
    let is = |c: &Copie| c.counted_id() == Some(e.id.as_str());
    match e.categorie {
        Categorie::Alimentation => sac
            .articles
            .iter()
            .filter(|a| is(&a.copie))
            .map(|a| a.quantite)
            .sum(),
        Categorie::Hydratation => sac
            .contenants
            .iter()
            .filter(|c| is(&c.copie))
            .map(|c| c.quantite)
            .sum(),
        Categorie::Vetement => sac.vetements.iter().filter(|c| is(&c.copie)).count() as u32,
        Categorie::Alpinisme => e
            .item()
            .map(|i| mat.get(i))
            .filter(|r| r.emporte && is(&r.copie))
            .map_or(0, |_| 1),
    }
}

/// The counter's cap for `e` (99 food, 9 others; a US-34 row holds one).
pub fn cap(e: &Entree) -> u32 {
    let sac_cap = match e.categorie {
        Categorie::Alimentation => crate::physio::sac::QTY_MAX,
        Categorie::Hydratation => hydratation::QTY.1,
        Categorie::Vetement => thermique::MAX_COUCHES as u32,
        Categorie::Alpinisme => 1,
    };
    e.categorie.cap().min(sac_cap)
}

/// « + » (or Entrée): one more unit of `e`, copied at `revision`. Returns
/// the new count.
pub fn add_one(
    sac: &mut Sac,
    mat: &mut MaterielSac,
    e: &Entree,
    revision: &str,
) -> Result<u32, &'static str> {
    let n = count(sac, mat, e);
    if n >= cap(e) {
        return Err(ERR_CAP);
    }
    let is = |c: &Copie| c.counted_id() == Some(e.id.as_str());
    match e.categorie {
        Categorie::Alimentation => {
            if let Some(a) = sac.articles.iter_mut().find(|a| is(&a.copie)) {
                a.quantite += 1;
            } else {
                sac.add(e.to_article(revision).ok_or(ERR_UNUSABLE)?)?;
            }
        }
        Categorie::Hydratation => {
            if let Some(c) = sac.contenants.iter_mut().find(|c| is(&c.copie)) {
                c.quantite += 1;
            } else {
                sac.add_contenant(e.to_contenant(revision).ok_or(ERR_UNUSABLE)?)?;
            }
        }
        Categorie::Vetement => {
            sac.add_couche(e.to_couche(revision).ok_or(ERR_UNUSABLE)?)?;
        }
        Categorie::Alpinisme => {
            let (item, row) = e.to_item_sac(revision).ok_or(ERR_UNUSABLE)?;
            *mat.get_mut(item) = row;
        }
    }
    Ok(n + 1)
}

/// A line removed at 0, kept 5 s for « Annuler ».
#[derive(Clone, Debug, PartialEq)]
pub enum Retrait {
    Article(usize, Article),
    Contenant(usize, Contenant),
    Couche(usize, Couche),
    Materiel(Item, ItemSac),
}

impl Retrait {
    pub fn nom(&self) -> String {
        match self {
            Retrait::Article(_, a) => a.nom.clone(),
            Retrait::Contenant(_, c) => c.nom.clone(),
            Retrait::Couche(_, c) => c.nom.clone(),
            Retrait::Materiel(i, r) => r.nom.clone().unwrap_or_else(|| i.title().to_string()),
        }
    }
}

/// « − »: one unit less of `e`. At 0 the line leaves the Sac: the removed
/// line is returned (undoable). `Ok(None)`: still in the Sac.
pub fn remove_one(sac: &mut Sac, mat: &mut MaterielSac, e: &Entree) -> Option<Retrait> {
    let is = |c: &Copie| c.counted_id() == Some(e.id.as_str());
    match e.categorie {
        Categorie::Alimentation => {
            let i = sac.articles.iter().position(|a| is(&a.copie))?;
            if sac.articles[i].quantite > 1 {
                sac.articles[i].quantite -= 1;
                None
            } else {
                Some(Retrait::Article(i, sac.articles.remove(i)))
            }
        }
        Categorie::Hydratation => {
            let i = sac.contenants.iter().position(|c| is(&c.copie))?;
            if sac.contenants[i].quantite > 1 {
                sac.contenants[i].quantite -= 1;
                None
            } else {
                Some(Retrait::Contenant(i, sac.contenants.remove(i)))
            }
        }
        Categorie::Vetement => {
            let i = sac.vetements.iter().rposition(|c| is(&c.copie))?;
            let c = sac.vetements.remove(i);
            // The last unit leaves: undoable; another copy stays: done.
            (!sac.vetements.iter().any(|c| is(&c.copie))).then_some(Retrait::Couche(i, c))
        }
        Categorie::Alpinisme => {
            let item = e.item()?;
            let row = mat.get(item);
            if !(row.emporte && is(&row.copie)) {
                return None;
            }
            let old = row.clone();
            *mat.get_mut(item) = MaterielSac::default().get(item).clone();
            Some(Retrait::Materiel(item, old))
        }
    }
}

/// « Annuler » within 5 s: the line comes back where it was.
pub fn undo(sac: &mut Sac, mat: &mut MaterielSac, r: Retrait) {
    match r {
        Retrait::Article(i, a) => sac.articles.insert(i.min(sac.articles.len()), a),
        Retrait::Contenant(i, c) => sac.contenants.insert(i.min(sac.contenants.len()), c),
        Retrait::Couche(i, c) => sac.vetements.insert(i.min(sac.vetements.len()), c),
        Retrait::Materiel(item, row) => *mat.get_mut(item) = row,
    }
}

/// The removal can still be undone at `now_s` (removed at `at_s`).
pub fn undo_open(at_s: f64, now_s: f64) -> bool {
    now_s >= at_s && now_s - at_s < super::UNDO_S
}

// ---------------------------------------------------------------------------
// Récents (D38-8)

/// `id` added: first of the list, at most 12, no duplicate.
pub fn push_recent(recents: &mut Vec<String>, id: &str) {
    recents.retain(|r| r != id);
    recents.insert(0, id.to_string());
    recents.truncate(super::RECENTS_MAX);
}

/// The stored list (`localStorage`), sanitised: ids only, 12 at most.
pub fn recents_from_json(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(text) {
        for id in items.iter().filter_map(|v| v.as_str()) {
            if super::is_id_like(id) && !out.iter().any(|o| o == id) {
                out.push(id.to_string());
            }
        }
    }
    out.truncate(super::RECENTS_MAX);
    out
}

pub fn recents_to_json(recents: &[String]) -> String {
    serde_json::to_string(&recents[..recents.len().min(super::RECENTS_MAX)]).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// The line's form saved (D38-7: a changed copy is « modifié »)

/// `new` replaces `old` after the form: it keeps the copy metadata, marked
/// « modifié » when a copied value changed (the quantity does not count).
pub fn edited_article(old: &Article, new: &mut Article) {
    new.copie = old.copie.clone();
    let changed = old.nom != new.nom
        || old.glucides_g_par_portion != new.glucides_g_par_portion
        || old.kind != new.kind
        || old.masse_g_par_portion != new.masse_g_par_portion;
    new.copie.edited(changed);
}

/// As [`edited_article`] (quantity and « plein » are the user's).
pub fn edited_contenant(old: &Contenant, new: &mut Contenant) {
    new.copie = old.copie.clone();
    let changed = old.nom != new.nom
        || old.contenance_l != new.contenance_l
        || old.masse_vide_g != new.masse_vide_g
        || old.filtre != new.filtre;
    new.copie.edited(changed);
}

/// As [`edited_article`] (« portée » is the user's).
pub fn edited_couche(old: &Couche, new: &mut Couche) {
    new.copie = old.copie.clone();
    let changed = old.nom != new.nom
        || old.type_couche != new.type_couche
        || old.masse_g != new.masse_g
        || old.impermeable != new.impermeable
        || old.clo != new.clo
        || old.coupe_vent != new.coupe_vent;
    new.copie.edited(changed);
}

/// A US-34 mass typed on a catalogue copy marks it « modifié ».
pub fn edited_item_mass(row: &mut ItemSac, kg: f64) {
    let changed = row.masse_kg != kg;
    row.masse_kg = kg;
    row.copie.edited(changed);
}
