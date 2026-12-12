//! « Catalogue d'équipements et de ravitaillement » (US-38): the static
//! versioned catalogue of real products (`catalogue-equipements.v1.json`,
//! D38-1), its validation (the mirror of `npm run catalogue:verifier`, so
//! `cargo test` refuses an invalid shipped file), the search and the
//! filters of the drawer (D38-4, D38-5), the « Récents » list (D38-8), and
//! the copy of an entry into the Sac (D38-2): every line of the Sac is a
//! copy carrying [`copie::Copie`]; the engine reads the copy only.
//!
//! Pure and native. The viewer fetches the file at runtime (it is never
//! compiled into the wasm); the tests read the shipped file with
//! `include_str!` under `#[cfg(test)]` only.
//!
//! * [`copie`]: `origine`, `reference { id, revision, statut }`, `modifie`;
//! * [`sac`]: entry → Article / Contenant / Couche / US-34 row, counters
//!   « − n + » with the caps 99 / 9, removal and undo, update proposals;
//! * [`search`]: case- and accent-insensitive search, AND of words by word
//!   prefix, ranking, category and brand chips, result counter, Récents;
//! * [`ui`]: the drawer, the compact « Dans le Sac » list and the per-line
//!   pills (HTML strings).
//!
//! Neutral (D38-9, decision 6.9): plain text, no logo, image, brand
//! colour, price, clickable link, rating, popularity or « recommandé ».
//! Nothing here is broadcast (US-24).

pub mod copie;
pub mod sac;
pub mod search;
pub mod ui;

#[cfg(test)]
pub(crate) mod tests;

use serde::Deserialize;

pub use copie::{Copie, Origine, Reference, Statut};

/// Served with the app (Trunk `copy-dir donnees`), fetched at the first
/// opening of the Sac or the drawer.
pub const URL: &str = "donnees/catalogue-equipements.v1.json";
/// The only `version_schema` this build reads (a break creates the v2).
pub const VERSION_SCHEMA: u64 = 1;
/// « Récents » (D38-8): this many ids at most, on this computer only.
pub const RECENTS_KEY: &str = "pyren3d.catalogue.recents.v1";
pub const RECENTS_MAX: usize = 12;
/// Caps of the counter (designer hypothesis, D38-6).
pub const CAP_ALIMENTATION: u32 = 99;
pub const CAP_AUTRES: u32 = 9;
/// The removal at 0 can be undone this long, s.
pub const UNDO_S: f64 = 5.0;
/// « Générique »: an article without a brand, always listed last.
pub const GENERIQUE: &str = "Générique";

/// The four blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Categorie {
    Alimentation,
    Hydratation,
    Vetement,
    Alpinisme,
}

impl Categorie {
    pub const ALL: [Categorie; 4] = [
        Categorie::Alimentation,
        Categorie::Hydratation,
        Categorie::Vetement,
        Categorie::Alpinisme,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Categorie::Alimentation => "alimentation",
            Categorie::Hydratation => "hydratation",
            Categorie::Vetement => "vetement",
            Categorie::Alpinisme => "alpinisme",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// The chip: « Alimentation », « Hydratation », « Vêtements »,
    /// « Alpinisme ».
    pub fn label(self) -> &'static str {
        match self {
            Categorie::Alimentation => "Alimentation",
            Categorie::Hydratation => "Hydratation",
            Categorie::Vetement => "Vêtements",
            Categorie::Alpinisme => "Alpinisme",
        }
    }

    /// The counter's cap: 99 portions of food, 9 of anything else.
    pub fn cap(self) -> u32 {
        match self {
            Categorie::Alimentation => CAP_ALIMENTATION,
            _ => CAP_AUTRES,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Verification {
    pub statut: Statut,
    #[serde(default)]
    pub le: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Source {
    #[serde(rename = "type")]
    pub type_source: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub consulte_le: Option<String>,
}

impl Source {
    /// « fiche fabricant », « emballage »…
    pub fn type_label(&self) -> String {
        match self.type_source.as_str() {
            "fiche_fabricant" => "fiche fabricant".into(),
            "emballage" => "emballage".into(),
            "pesee_personnelle" => "pesée personnelle".into(),
            "norme" => "norme".into(),
            "hypothese_designer" => "hypothèse designer".into(),
            other => other.replace('_', " "),
        }
    }
}

/// Which carbohydrates (D38-11: `non_precise` is read as glucose only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeGlucides {
    GlucoseSeul,
    GlucoseFructose,
    NonPrecise,
}

impl TypeGlucides {
    /// What the engine reads: glucose + fructose only when declared so.
    pub fn kind(self) -> crate::physio::sac::CarbKind {
        match self {
            TypeGlucides::GlucoseFructose => crate::physio::sac::CarbKind::GlucoseFructose,
            _ => crate::physio::sac::CarbKind::Glucose,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            TypeGlucides::GlucoseSeul => "glucose seul",
            TypeGlucides::GlucoseFructose => "glucose + fructose",
            TypeGlucides::NonPrecise => "type non précisé → glucose seul",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Ratio {
    pub glucose: f64,
    pub fructose: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BlocAlimentation {
    /// `gel`, `puree`, `barre`, `boisson`, `solide`.
    pub forme: String,
    pub glucides_g: f64,
    pub type_glucides: TypeGlucides,
    /// Shown only, never read by the engine (D38-11).
    #[serde(default)]
    pub ratio_glucose_fructose: Option<Ratio>,
    /// A drink mix: the water it is dissolved in (D38-17, shown).
    #[serde(default)]
    pub dilution_ml: Option<f64>,
    #[serde(default)]
    pub sodium_mg: Option<f64>,
    #[serde(default)]
    pub cafeine_mg: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Filtration {
    #[serde(default)]
    pub retient: Vec<String>,
    #[serde(default)]
    pub ne_traite_pas: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BlocHydratation {
    /// `flasque`, `poche`, `bouteille`, `flasque_filtrante`, `filtre`.
    #[serde(rename = "type")]
    pub type_contenant: String,
    pub volume_ml: f64,
    #[serde(default)]
    pub filtration: Option<Filtration>,
}

impl BlocHydratation {
    /// A filter (« Remplir et filtrer », decision 38.1 A).
    pub fn filtre(&self) -> bool {
        matches!(self.type_contenant.as_str(), "flasque_filtrante" | "filtre")
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BlocVetement {
    pub couche: String,
    pub zone: String,
    pub type_iso9920: String,
    /// `None`: the clo of the ISO 9920 type (D38-10).
    pub clo: Option<f64>,
    #[serde(default)]
    pub clo_origine: Option<String>,
    pub impermeable: bool,
    pub coupe_vent: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BlocAlpinisme {
    /// `crampons`, `piolet`, `batons`.
    #[serde(rename = "type")]
    pub type_materiel: String,
    pub usages: Vec<String>,
    #[serde(default)]
    pub materiau: Option<String>,
    #[serde(default)]
    pub longueur_cm: Option<f64>,
    #[serde(default)]
    pub fixation: Option<String>,
}

/// One article of the catalogue (free `x_…` fields are ignored).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Entree {
    pub id: String,
    pub categorie: Categorie,
    pub marque: String,
    pub produit: String,
    #[serde(default)]
    pub variante: Option<String>,
    pub masse_g: f64,
    #[serde(default)]
    pub alias: Vec<String>,
    pub verification: Verification,
    #[serde(default)]
    pub source: Option<Source>,
    #[serde(default)]
    pub notes: Option<String>,
    /// Hidden from the picker, never deleted (D38-16).
    #[serde(default)]
    pub retire: bool,
    #[serde(default)]
    pub alimentation: Option<BlocAlimentation>,
    #[serde(default)]
    pub hydratation: Option<BlocHydratation>,
    #[serde(default)]
    pub vetement: Option<BlocVetement>,
    #[serde(default)]
    pub alpinisme: Option<BlocAlpinisme>,
}

impl Entree {
    pub fn generique(&self) -> bool {
        self.marque == GENERIQUE
    }

    pub fn verifie(&self) -> bool {
        self.verification.statut == Statut::Verifie
    }

    /// « Marque Produit » (the brand not repeated: « Clif Bar »).
    pub fn titre(&self) -> String {
        if self.generique() {
            return self.produit.clone();
        }
        if crate::search::fold_name(&self.produit)
            .starts_with(&crate::search::fold_name(&self.marque))
        {
            self.produit.clone()
        } else {
            format!("{} {}", self.marque, self.produit)
        }
    }

    /// « Produit · variante » of a result row.
    pub fn ligne(&self) -> String {
        match &self.variante {
            Some(v) => format!("{} · {v}", self.titre()),
            None => self.titre(),
        }
    }

    /// The name of the copy in the Sac (40 characters at most): the title,
    /// with the size of a container or of mountaineering gear (« Salomon
    /// Soft Flask 500 ml », « Petzl Ride 45 cm »).
    pub fn nom_copie(&self) -> String {
        let titre = self.titre();
        let taille = matches!(
            self.categorie,
            Categorie::Hydratation | Categorie::Alpinisme
        )
        .then(|| self.variante.as_deref())
        .flatten()
        .map(|v| {
            let v = v.split(" (").next().unwrap_or(v);
            v.split(", ").next().unwrap_or(v).trim().to_string()
        })
        .filter(|v| v.chars().any(|c| c.is_ascii_digit()));
        let full = match taille {
            Some(t) => format!("{titre} {t}"),
            None => titre.clone(),
        };
        let pick = if full.chars().count() <= 40 {
            full
        } else {
            titre
        };
        if pick.chars().count() <= 40 {
            pick
        } else {
            let mut s: String = pick.chars().take(39).collect();
            s = s.trim_end().to_string();
            s.push('…');
            s
        }
    }
}

/// The catalogue as read (unknown root `x_…` fields ignored; an entry that
/// does not parse — a future enum value — is skipped and counted).
#[derive(Clone, Debug, PartialEq)]
pub struct Catalogue {
    pub revision: String,
    pub avertissement: String,
    pub articles: Vec<Entree>,
    /// Entries this build could not read (left out).
    pub ignored: usize,
}

impl Catalogue {
    /// Lenient read for the app: `Err` only for a broken text, another
    /// `version_schema` or a missing root field.
    pub fn parse(text: &str) -> Result<Self, String> {
        let v: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("catalogue : {e}"))?;
        let o = v.as_object().ok_or("catalogue : objet attendu")?;
        if o.get("version_schema").and_then(|x| x.as_u64()) != Some(VERSION_SCHEMA) {
            return Err("catalogue : version_schema 1 attendue".into());
        }
        let revision = o
            .get("revision")
            .and_then(|x| x.as_str())
            .ok_or("catalogue : revision manquante")?
            .to_string();
        let avertissement = o
            .get("avertissement")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        let items = o
            .get("articles")
            .and_then(|x| x.as_array())
            .ok_or("catalogue : articles manquants")?;
        let mut articles = Vec::with_capacity(items.len());
        let mut ignored = 0;
        for item in items {
            match serde_json::from_value::<Entree>(item.clone()) {
                Ok(e) if e.block_ok() => articles.push(e),
                _ => ignored += 1,
            }
        }
        Ok(Self {
            revision,
            avertissement,
            articles,
            ignored,
        })
    }

    /// The entries offered in the picker (decision 38.2 A): not retired,
    /// and verified — `a_verifier` ones in a preview build only.
    pub fn offered(&self, preview: bool) -> impl Iterator<Item = &Entree> {
        self.articles
            .iter()
            .filter(move |e| !e.retire && (e.verifie() || preview))
    }

    pub fn get(&self, id: &str) -> Option<&Entree> {
        self.articles.iter().find(|e| e.id == id)
    }
}

impl Entree {
    /// The block of its category is there (and only usable values).
    fn block_ok(&self) -> bool {
        let finite = self.masse_g.is_finite() && self.masse_g > 0.0;
        finite
            && match self.categorie {
                Categorie::Alimentation => self.alimentation.is_some(),
                Categorie::Hydratation => self.hydratation.is_some(),
                Categorie::Vetement => self.vetement.is_some(),
                Categorie::Alpinisme => self.alpinisme.is_some(),
            }
    }
}

/// Is the build a preview (decision 38.2 A: `a_verifier` entries shown with
/// the « à vérifier » pill)? `?catalogue=apercu`, or a local server.
pub fn preview_build(search: &str, hostname: &str) -> bool {
    search
        .trim_start_matches('?')
        .split('&')
        .any(|kv| kv == "catalogue=apercu")
        || matches!(hostname, "localhost" | "127.0.0.1" | "[::1]")
}

// ---------------------------------------------------------------------------
// Validation: the mirror of `tools/catalogue-verifier.mjs`

const SOURCES: [&str; 5] = [
    "fiche_fabricant",
    "emballage",
    "pesee_personnelle",
    "norme",
    "hypothese_designer",
];
const FORMES: [&str; 5] = ["gel", "puree", "barre", "boisson", "solide"];
const TYPES_HYDRATATION: [&str; 5] = [
    "flasque",
    "poche",
    "bouteille",
    "flasque_filtrante",
    "filtre",
];
const COUCHES: [&str; 4] = ["base", "intermediaire", "isolante", "externe"];
const TYPES_ALPINISME: [&str; 3] = ["crampons", "piolet", "batons"];
const USAGES: [&str; 3] = ["neve", "glacier", "pente_raide"];
const ARTICLE_FIELDS: [&str; 15] = [
    "id",
    "categorie",
    "marque",
    "produit",
    "variante",
    "masse_g",
    "alias",
    "verification",
    "source",
    "notes",
    "retire",
    "alimentation",
    "hydratation",
    "vetement",
    "alpinisme",
];

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

fn is_id(s: &str) -> bool {
    !s.is_empty()
        && s.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// Every error of a catalogue text against the id registry (one id per
/// line, `#` comments): schema, unique ids, no id disappeared, a verified
/// entry has a source and a date, a numeric clo has its origin. Empty when
/// valid.
pub fn validate(text: &str, ids_registry: &str) -> Vec<String> {
    let mut errs = Vec::new();
    let v: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return vec![format!("JSON illisible : {e}")],
    };
    let Some(o) = v.as_object() else {
        return vec!["racine : objet attendu".into()];
    };
    for k in o.keys() {
        if !matches!(
            k.as_str(),
            "$schema" | "version_schema" | "revision" | "avertissement" | "articles"
        ) && !k.starts_with("x_")
        {
            errs.push(format!("racine.{k} : champ inconnu"));
        }
    }
    if o.get("version_schema").and_then(|x| x.as_u64()) != Some(VERSION_SCHEMA) {
        errs.push("version_schema : la constante 1 est attendue".into());
    }
    if !o
        .get("revision")
        .and_then(|x| x.as_str())
        .is_some_and(is_date)
    {
        errs.push("revision : date AAAA-MM-JJ attendue".into());
    }
    if !o
        .get("avertissement")
        .and_then(|x| x.as_str())
        .is_some_and(|s| !s.trim().is_empty())
    {
        errs.push("avertissement : texte attendu".into());
    }
    let Some(items) = o.get("articles").and_then(|x| x.as_array()) else {
        errs.push("articles : liste attendue".into());
        return errs;
    };
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for (i, a) in items.iter().enumerate() {
        let p = format!("articles[{i}]");
        let Some(ao) = a.as_object() else {
            errs.push(format!("{p} : objet attendu"));
            continue;
        };
        for k in ao.keys() {
            if !ARTICLE_FIELDS.contains(&k.as_str()) && !k.starts_with("x_") {
                errs.push(format!("{p}.{k} : champ inconnu"));
            }
        }
        let id = ao.get("id").and_then(|x| x.as_str()).unwrap_or_default();
        if !is_id(id) {
            errs.push(format!("{p}.id : minuscules ASCII et tirets attendus"));
        }
        if let Some(j) = seen.get(id) {
            errs.push(format!("{p}.id « {id} » : déjà présent (articles[{j}])"));
        } else {
            seen.insert(id.to_string(), i);
        }
        let entry = match serde_json::from_value::<Entree>(a.clone()) {
            Ok(e) => e,
            Err(e) => {
                errs.push(format!("{p} : {e}"));
                continue;
            }
        };
        if entry.marque.trim().is_empty() || entry.produit.trim().is_empty() {
            errs.push(format!("{p} : marque et produit requis"));
        }
        if !(entry.masse_g.is_finite() && entry.masse_g > 0.0) {
            errs.push(format!("{p}.masse_g : nombre > 0 attendu"));
        }
        if let Some(s) = &entry.source {
            if !SOURCES.contains(&s.type_source.as_str()) {
                errs.push(format!("{p}.source.type : inconnu"));
            }
            if s.type_source == "fiche_fabricant" && (s.url.is_none() || s.consulte_le.is_none()) {
                errs.push(format!("{p}.source : fiche fabricant sans url ni date"));
            }
            if s.consulte_le.as_deref().is_some_and(|d| !is_date(d)) {
                errs.push(format!("{p}.source.consulte_le : date attendue"));
            }
        }
        if entry.verifie() {
            if !entry.verification.le.as_deref().is_some_and(is_date) {
                errs.push(format!(
                    "{p}.verification.le : date exigée pour « verifie »"
                ));
            }
            match &entry.source {
                None => errs.push(format!("{p}.source : exigée pour une entrée vérifiée")),
                Some(s) => {
                    if s.url.as_deref().is_none_or(|u| u.trim().is_empty()) {
                        errs.push(format!("{p}.source.url : exigée pour une entrée vérifiée"));
                    }
                    if !s.consulte_le.as_deref().is_some_and(is_date) {
                        errs.push(format!(
                            "{p}.source.consulte_le : date exigée pour une entrée vérifiée"
                        ));
                    }
                }
            }
        }
        let block = match entry.categorie {
            Categorie::Alimentation => entry.alimentation.as_ref().map(|b| {
                let mut e = Vec::new();
                if !FORMES.contains(&b.forme.as_str()) {
                    e.push("forme inconnue");
                }
                if !(b.glucides_g.is_finite() && b.glucides_g >= 0.0) {
                    e.push("glucides_g ≥ 0 attendu");
                }
                e
            }),
            Categorie::Hydratation => entry.hydratation.as_ref().map(|b| {
                let mut e = Vec::new();
                if !TYPES_HYDRATATION.contains(&b.type_contenant.as_str()) {
                    e.push("type inconnu");
                }
                if !(b.volume_ml.is_finite() && b.volume_ml > 0.0) {
                    e.push("volume_ml > 0 attendu");
                }
                e
            }),
            Categorie::Vetement => entry.vetement.as_ref().map(|b| {
                let mut e = Vec::new();
                if !COUCHES.contains(&b.couche.as_str()) {
                    e.push("couche inconnue");
                }
                if crate::physio::thermique::TypeCouche::parse(&b.type_iso9920).is_none() {
                    e.push("type_iso9920 inconnu");
                }
                match b.clo {
                    Some(c) if !(c.is_finite() && c > 0.0) => e.push("clo > 0 attendu"),
                    Some(_) if b.clo_origine.as_deref().is_none_or(|o| o.trim().is_empty()) => {
                        e.push("clo chiffré : clo_origine exigé")
                    }
                    None if b.clo_origine.is_some() => e.push("clo_origine sans clo"),
                    _ => {}
                }
                e
            }),
            Categorie::Alpinisme => entry.alpinisme.as_ref().map(|b| {
                let mut e = Vec::new();
                if !TYPES_ALPINISME.contains(&b.type_materiel.as_str()) {
                    e.push("type inconnu");
                }
                let uniq: std::collections::HashSet<_> = b.usages.iter().collect();
                if b.usages.is_empty()
                    || uniq.len() != b.usages.len()
                    || b.usages.iter().any(|u| !USAGES.contains(&u.as_str()))
                {
                    e.push("usages ⊂ neve, glacier, pente_raide (non vide) attendus");
                }
                e
            }),
        };
        match block {
            None => errs.push(format!("{p} : bloc « {} » manquant", entry.categorie.key())),
            Some(list) => {
                for m in list {
                    errs.push(format!("{p}.{} : {m}", entry.categorie.key()));
                }
            }
        }
    }
    for id in ids_registry
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        if !seen.contains_key(id) {
            errs.push(format!(
                "id « {id} » disparu : ne jamais supprimer un id, utiliser \"retire\": true"
            ));
        }
    }
    errs
}

/// An id of the catalogue's form (`marque-produit-variante`).
pub(crate) fn is_id_like(s: &str) -> bool {
    is_id(s)
}
