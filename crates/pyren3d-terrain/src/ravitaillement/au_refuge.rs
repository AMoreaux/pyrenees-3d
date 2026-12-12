//! The Sac's « Au refuge » sub-section (choice 36.1 C): what the runner
//! plans to take in a guarded refuge — name, carbohydrates per portion,
//! type (glucose / glucose + fructose, as US-28), mass, quantity, mode
//! (« consommé sur place » or « emporté ») and the target refuge (a given
//! guarded refuge or gîte, or « premier refuge gardé ouvert »).
//!
//! No value is invented (rule US-28): an article is either typed
//! (« Personnalisé ») or copied from a source whose values were typed or
//! verified elsewhere — an article of the Sac (typed by the user) or an
//! entry of the food catalogue [`catalogue`] (`catalogue-aliments.v1.json`,
//! shipped empty: the US-38 catalogue of real brands fills it, each entry
//! with its verification status; the picker hides the group while it is
//! empty).
//!
//! Stored with the Sac: its own `localStorage` key and its own nullable
//! column `public.sac.au_refuge` (migration `20261212120000_au_refuge.sql`),
//! like the US-34 gear; an account whose table predates the column keeps
//! the articles on this device. Never broadcast (US-24).

use serde::{Deserialize, Serialize};

use crate::physio::profile::parse_number;
use crate::physio::sac::{Article, ArticleDraft, ArticleField, CarbKind};

/// `localStorage` key of the « Au refuge » articles.
pub const LOCAL_KEY: &str = "pyren3d.sac.au_refuge.v1";
pub const LOCAL_VERSION: u32 = 1;
/// The account's column (a unit test checks the migration).
pub const COLUMN: &str = "au_refuge";
/// At most this many « au refuge » articles.
pub const MAX_ARTICLES: usize = 10;
pub const ERR_FULL: &str = "Au refuge : 10 articles au plus.";
pub const ERR_TARGET: &str = "Refuge visé inconnu.";
/// The target « premier refuge gardé ouvert ».
pub const PREMIER: &str = "premier";

/// How the article is taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Eaten at the refuge: immediate intake (US-28 absorption).
    #[default]
    SurPlace,
    /// Carried away: joins the run's Sac with its mass (`carried_kg`).
    Emporte,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::SurPlace => "sur_place",
            Mode::Emporte => "emporte",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        match key {
            "sur_place" => Some(Mode::SurPlace),
            "emporte" => Some(Mode::Emporte),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::SurPlace => "consommé sur place",
            Mode::Emporte => "emporté",
        }
    }
}

/// One « au refuge » article.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuRefuge {
    pub nom: String,
    pub glucides_g_par_portion: f64,
    pub kind: CarbKind,
    pub masse_g_par_portion: f64,
    pub quantite: u32,
    pub mode: Mode,
    /// `premier` or the OSM id of the refuge (`way/220270171`).
    pub cible: String,
}

impl AuRefuge {
    /// The US-28 article it is (same limits, same messages).
    pub fn article(&self) -> Article {
        Article {
            nom: self.nom.clone(),
            glucides_g_par_portion: self.glucides_g_par_portion,
            kind: self.kind,
            masse_g_par_portion: self.masse_g_par_portion,
            quantite: self.quantite,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.article().is_valid() && valid_target(&self.cible)
    }

    pub fn carbs_g(&self) -> f64 {
        self.glucides_g_par_portion * f64::from(self.quantite)
    }

    pub fn mass_g(&self) -> f64 {
        self.masse_g_par_portion * f64::from(self.quantite)
    }

    pub fn premier(&self) -> bool {
        self.cible == PREMIER
    }

    /// Planned for refuge `osm_id` by name (not « premier »).
    pub fn for_refuge(&self, osm_id: &str) -> bool {
        self.cible == osm_id
    }
}

/// `premier`, or an OSM id `way/123` / `node/123` / `relation/123`.
pub fn valid_target(cible: &str) -> bool {
    if cible == PREMIER {
        return true;
    }
    match cible.split_once('/') {
        Some((t, n)) => {
            matches!(t, "way" | "node" | "relation")
                && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
        }
        None => false,
    }
}

/// The form, as typed (decimal comma accepted): the US-28 article draft
/// plus the mode and the target.
#[derive(Clone, Debug, PartialEq)]
pub struct AuRefugeDraft {
    pub article: ArticleDraft,
    pub mode: Mode,
    pub cible: String,
}

impl Default for AuRefugeDraft {
    fn default() -> Self {
        Self {
            article: ArticleDraft {
                quantite: "1".into(),
                ..ArticleDraft::default()
            },
            mode: Mode::SurPlace,
            cible: PREMIER.into(),
        }
    }
}

impl AuRefugeDraft {
    /// « Personnalisé »: everything blank but the quantity (1), « consommé
    /// sur place », « premier refuge gardé ouvert ».
    pub fn personnalise() -> Self {
        Self::default()
    }

    /// Copied from an article of the Sac (values typed by the user): name,
    /// carbohydrates, type and mass; quantity 1.
    pub fn from_sac_article(a: &Article) -> Self {
        let mut article = ArticleDraft::from_article(a);
        article.quantite = "1".into();
        Self {
            article,
            ..Self::default()
        }
    }

    /// Copied from a catalogue entry (its verified values).
    pub fn from_catalogue(e: &catalogue::Entree) -> Self {
        Self::from_sac_article(&Article {
            nom: e.nom.clone(),
            glucides_g_par_portion: e.glucides_g_par_portion,
            kind: e.kind,
            masse_g_par_portion: e.masse_g_par_portion,
            quantite: 1,
        })
    }

    pub fn from_article(a: &AuRefuge) -> Self {
        Self {
            article: ArticleDraft::from_article(&a.article()),
            mode: a.mode,
            cible: a.cible.clone(),
        }
    }

    /// The article, or every error. Nothing is filled in for the user.
    pub fn validate(&self) -> Result<AuRefuge, Vec<(ArticleField, &'static str)>> {
        let a = self.article.validate();
        let target_ok = valid_target(&self.cible);
        match a {
            Ok(a) if target_ok => Ok(AuRefuge {
                nom: a.nom,
                glucides_g_par_portion: a.glucides_g_par_portion,
                kind: a.kind,
                masse_g_par_portion: a.masse_g_par_portion,
                quantite: a.quantite,
                mode: self.mode,
                cible: self.cible.clone(),
            }),
            Ok(_) => Err(vec![(ArticleField::Nom, ERR_TARGET)]),
            Err(e) => Err(e),
        }
    }
}

/// The « Au refuge » articles of the Sac.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AuRefugeSac {
    pub articles: Vec<AuRefuge>,
}

impl AuRefugeSac {
    pub fn is_empty(&self) -> bool {
        self.articles.is_empty()
    }

    pub fn add(&mut self, a: AuRefuge) -> Result<(), &'static str> {
        if self.articles.len() >= MAX_ARTICLES {
            return Err(ERR_FULL);
        }
        if !a.is_valid() {
            return Err(ERR_TARGET);
        }
        self.articles.push(a);
        Ok(())
    }

    /// Articles from untrusted JSON: invalid ones dropped, at most 10.
    pub fn sanitise(value: Option<&serde_json::Value>) -> Self {
        let articles = value
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|i| serde_json::from_value::<AuRefuge>(i.clone()).ok())
                    .map(|mut a| {
                        a.nom = a.nom.trim().to_string();
                        a
                    })
                    .filter(AuRefuge::is_valid)
                    .take(MAX_ARTICLES)
                    .collect()
            })
            .unwrap_or_default();
        Self { articles }
    }

    pub fn to_local_json(&self) -> String {
        serde_json::json!({ "version": LOCAL_VERSION, "articles": self.articles }).to_string()
    }

    pub fn from_local_json(text: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        if v.get("version").and_then(|x| x.as_u64()) != Some(u64::from(LOCAL_VERSION)) {
            return None;
        }
        Some(Self::sanitise(v.get("articles")))
    }

    /// The column of the account's row: `null` when empty.
    pub fn row_value(&self) -> serde_json::Value {
        if self.articles.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::to_value(&self.articles).unwrap_or(serde_json::Value::Null)
        }
    }

    /// Adds the column to a `public.sac` row (only when the table has it).
    pub fn add_to_row(&self, row: &mut serde_json::Value) {
        if let Some(o) = row.as_object_mut() {
            o.insert(COLUMN.to_string(), self.row_value());
        }
    }

    /// The articles of a row read back: `None` when the column is absent
    /// (a table without it), else sanitised (`null` = none).
    pub fn from_row(row: &serde_json::Value) -> Option<Self> {
        let v = row.as_object()?.get(COLUMN)?;
        Some(Self::sanitise(Some(v)))
    }
}

/// « 1 » / « 2,5 » typed in a field → number (decimal comma).
pub fn number(text: &str) -> Option<f64> {
    parse_number(text).ok().flatten()
}

/// The food catalogue (`catalogue-aliments.v1.json`), shipped empty: the
/// US-38 catalogue of real brands fills it (decision 38.2: each entry
/// carries its verification status; only verified entries are offered).
pub mod catalogue {
    use serde::Deserialize;
    use std::sync::OnceLock;

    use crate::physio::sac::CarbKind;

    pub const CATALOGUE_JSON: &str = include_str!("catalogue-aliments.v1.json");

    #[derive(Clone, Debug, PartialEq, Deserialize)]
    pub struct Entree {
        pub id: String,
        pub nom: String,
        #[serde(default)]
        pub marque: Option<String>,
        pub glucides_g_par_portion: f64,
        pub kind: CarbKind,
        pub masse_g_par_portion: f64,
        /// `verifie`, `a_verifier`… (38.2).
        pub statut_verification: String,
        pub source: String,
    }

    #[derive(Clone, Debug, PartialEq, Deserialize)]
    pub struct Catalogue {
        pub version: u32,
        pub entrees: Vec<Entree>,
    }

    impl Catalogue {
        pub fn parse(text: &str) -> Result<Self, String> {
            serde_json::from_str(text).map_err(|e| format!("catalogue-aliments : {e}"))
        }

        pub fn v1() -> &'static Catalogue {
            static C: OnceLock<Catalogue> = OnceLock::new();
            C.get_or_init(|| Catalogue::parse(CATALOGUE_JSON).expect("catalogue-aliments.v1.json"))
        }

        /// The entries offered: verified ones only.
        pub fn offered(&self) -> Vec<&Entree> {
            self.entrees
                .iter()
                .filter(|e| e.statut_verification == "verifie")
                .collect()
        }
    }
}
