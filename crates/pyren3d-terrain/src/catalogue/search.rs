//! The drawer's search and filters (D38-4, D38-5).
//!
//! * Search: case and accents ignored like the US-08 summit search
//!   ([`crate::search::fold_name`]); apostrophes and dots too (« arcteryx »
//!   finds Arc'teryx, « overstims » Overstim.s); fields: brand, product,
//!   variant, aliases and form / type; the words of the query combine in
//!   AND, each one matching the start of a word (« sal 500 »).
//! * Order: textual relevance (an exact word before a word start; brand
//!   and product before aliases, before variant and form), then
//!   alphabetical; « Générique » last. Never by popularity: nothing is
//!   counted.
//! * Filters: one category chip (Tout, Alimentation, Hydratation,
//!   Vêtements, Alpinisme, Récents); brand chips, several at once (OR
//!   between them, AND with the rest), the brands present in the category,
//!   alphabetical, « Générique » last.
//!
//! The index folds every entry once per load; a keystroke only compares
//! prefixes (1 000 entries: see `docs/catalogue.md` for the measure).

use super::{Catalogue, Categorie, Entree};
use crate::search::fold_name;

/// Brand chips shown before « + n ▾ ».
pub const MARQUES_VISIBLES: usize = 7;

/// The category chip (single choice).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Chip {
    #[default]
    Tout,
    Categorie(Categorie),
    Recents,
}

impl Chip {
    pub const ALL: [Chip; 6] = [
        Chip::Tout,
        Chip::Categorie(Categorie::Alimentation),
        Chip::Categorie(Categorie::Hydratation),
        Chip::Categorie(Categorie::Vetement),
        Chip::Categorie(Categorie::Alpinisme),
        Chip::Recents,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Chip::Tout => "tout",
            Chip::Categorie(c) => c.key(),
            Chip::Recents => "recents",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Chip::Tout => "Tout",
            Chip::Categorie(c) => c.label(),
            Chip::Recents => "Récents",
        }
    }
}

/// Weights of the fields.
const W_MAIN: u32 = 3;
const W_ALIAS: u32 = 2;
const W_MINOR: u32 = 1;

/// Words of a folded text: split on anything not alphanumeric, plus each
/// space-separated chunk and the whole text with that punctuation removed
/// (« arc'teryx » → arc, teryx, arcteryx; « Soft Flask » → softflask).
fn words(text: &str, weight: u32, out: &mut Vec<(String, u32)>) {
    let f = fold_name(text);
    for w in f
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        out.push((w.to_string(), weight));
    }
    for chunk in f.split_whitespace() {
        let squashed: String = chunk.chars().filter(|c| c.is_alphanumeric()).collect();
        if !squashed.is_empty() {
            out.push((squashed, weight));
        }
    }
    let all: String = f.chars().filter(|c| c.is_alphanumeric()).collect();
    if !all.is_empty() {
        out.push((all, weight.min(W_MINOR)));
    }
}

/// The query's words (folded, punctuation as a separator).
pub fn query_words(query: &str) -> Vec<String> {
    fold_name(query)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

#[derive(Clone, Debug)]
struct Indexed {
    /// Index in `Catalogue::articles`.
    at: usize,
    id: String,
    categorie: Categorie,
    marque: String,
    generique: bool,
    words: Vec<(String, u32)>,
    sort_key: String,
}

/// The offered entries, folded once.
#[derive(Clone, Debug, Default)]
pub struct Index {
    items: Vec<Indexed>,
}

impl Index {
    /// The entries offered (decision 38.2) of `cat`.
    pub fn new(cat: &Catalogue, preview: bool) -> Self {
        let items = cat
            .articles
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.retire && (e.verifie() || preview))
            .map(|(at, e)| Indexed {
                at,
                id: e.id.clone(),
                categorie: e.categorie,
                marque: e.marque.clone(),
                generique: e.generique(),
                words: entry_words(e),
                sort_key: fold_name(&e.ligne()),
            })
            .collect();
        Self { items }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Offered entries of the chip's category (Récents: those listed).
    fn in_chip<'a>(
        &'a self,
        chip: Chip,
        recents: &'a [String],
    ) -> impl Iterator<Item = &'a Indexed> + 'a {
        self.items.iter().filter(move |i| match chip {
            Chip::Tout => true,
            Chip::Categorie(c) => i.categorie == c,
            Chip::Recents => recents.contains(&i.id),
        })
    }

    /// The brand chips of the chip's category: alphabetical, « Générique »
    /// last.
    pub fn marques(&self, chip: Chip, recents: &[String]) -> Vec<String> {
        let mut v: Vec<(bool, String, String)> = Vec::new();
        for i in self.in_chip(chip, recents) {
            if !v.iter().any(|(_, _, m)| *m == i.marque) {
                v.push((i.generique, fold_name(&i.marque), i.marque.clone()));
            }
        }
        v.sort();
        v.into_iter().map(|(_, _, m)| m).collect()
    }

    /// The results, best first: indices in `Catalogue::articles`.
    pub fn resultats(&self, f: &Filtre<'_>) -> Vec<usize> {
        let q = query_words(f.query);
        let mut hits: Vec<(bool, std::cmp::Reverse<u32>, usize, &str, usize)> = Vec::new();
        for i in self.in_chip(f.chip, f.recents) {
            if !f.marques.is_empty() && !f.marques.contains(&i.marque) {
                continue;
            }
            let Some(score) = score(&i.words, &q) else {
                continue;
            };
            // Récents without a query: most recent first.
            let rank = if f.chip == Chip::Recents && q.is_empty() {
                f.recents
                    .iter()
                    .position(|r| *r == i.id)
                    .unwrap_or(usize::MAX)
            } else {
                0
            };
            hits.push((
                i.generique && f.chip != Chip::Recents,
                std::cmp::Reverse(score),
                rank,
                i.sort_key.as_str(),
                i.at,
            ));
        }
        hits.sort();
        hits.into_iter().map(|h| h.4).collect()
    }
}

fn entry_words(e: &Entree) -> Vec<(String, u32)> {
    let mut w = Vec::new();
    words(&e.marque, W_MAIN, &mut w);
    words(&e.produit, W_MAIN, &mut w);
    for a in &e.alias {
        words(a, W_ALIAS, &mut w);
    }
    if let Some(v) = &e.variante {
        words(v, W_MINOR, &mut w);
    }
    let kind = e
        .alimentation
        .as_ref()
        .map(|b| b.forme.clone())
        .or_else(|| e.hydratation.as_ref().map(|b| b.type_contenant.clone()))
        .or_else(|| e.vetement.as_ref().map(|b| b.type_iso9920.clone()))
        .or_else(|| e.alpinisme.as_ref().map(|b| b.type_materiel.clone()));
    if let Some(k) = kind {
        words(&k.replace('_', " "), W_MINOR, &mut w);
    }
    w.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    w.dedup_by(|a, b| a.0 == b.0);
    w
}

/// Every query word starts a word of the entry (AND); the score sums the
/// best match of each: exact word ×2, start ×1, times the field weight.
/// An empty query matches with 0.
fn score(words: &[(String, u32)], q: &[String]) -> Option<u32> {
    let mut total = 0;
    for t in q {
        let best = words
            .iter()
            .filter(|(w, _)| w.starts_with(t.as_str()))
            .map(|(w, weight)| if w == t { 2 * weight } else { *weight })
            .max()?;
        total += best;
    }
    Some(total)
}

/// What the drawer filters on.
#[derive(Clone, Copy, Debug)]
pub struct Filtre<'a> {
    pub query: &'a str,
    pub chip: Chip,
    /// Brand chips on (empty: every brand).
    pub marques: &'a [String],
    /// « Récents », most recent first.
    pub recents: &'a [String],
}

/// « 5 résultats », « 1 résultat », « Aucun résultat ».
pub fn compteur(n: usize) -> String {
    match n {
        0 => "Aucun résultat".into(),
        1 => "1 résultat".into(),
        n => format!("{n} résultats"),
    }
}

/// The brand chips still valid after a change of category (the others are
/// dropped).
pub fn garder_marques(selected: &[String], present: &[String]) -> Vec<String> {
    selected
        .iter()
        .filter(|m| present.contains(m))
        .cloned()
        .collect()
}
