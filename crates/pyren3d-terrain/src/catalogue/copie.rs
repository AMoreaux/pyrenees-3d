//! The copy of a catalogue entry in the Sac (D38-2): `origine`
//! (`catalogue` or `personnalise`), the reference `{ id, revision, statut }`
//! and `modifie`. Added with `#[serde(default)]` (flattened) to the
//! existing Sac lines — [`crate::physio::sac::Article`],
//! [`crate::physio::hydratation::Contenant`],
//! [`crate::physio::thermique::Couche`] and the US-34 rows
//! [`crate::physio::materiel::ItemSac`] — so a Sac saved before US-38 loads
//! unchanged (every line « Personnalisé »). The engine never reads these
//! fields: it reads the copied values only.

use serde::{Deserialize, Serialize};

/// Where a line of the Sac comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origine {
    /// Typed by the user (US-28 form and its equivalents), or saved before
    /// US-38.
    #[default]
    Personnalise,
    Catalogue,
}

impl Origine {
    pub fn is_personnalise(&self) -> bool {
        *self == Origine::Personnalise
    }
}

/// Verification status of an entry (decision 38.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Statut {
    #[default]
    AVerifier,
    Verifie,
}

impl Statut {
    pub fn key(self) -> &'static str {
        match self {
            Statut::AVerifier => "a_verifier",
            Statut::Verifie => "verifie",
        }
    }
}

/// The catalogue entry a copy was taken from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    pub id: String,
    /// The catalogue's `revision` at the copy (AAAA-MM-JJ).
    pub revision: String,
    pub statut: Statut,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The copy metadata of one line of the Sac (flattened into the line).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copie {
    #[serde(default, skip_serializing_if = "Origine::is_personnalise")]
    pub origine: Origine,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<Reference>,
    /// A catalogue copy whose values the user changed (« modifié »).
    #[serde(default, skip_serializing_if = "is_false")]
    pub modifie: bool,
}

impl Copie {
    /// A fresh copy of entry `id` at `revision`.
    pub fn catalogue(id: &str, revision: &str, statut: Statut) -> Self {
        Self {
            origine: Origine::Catalogue,
            reference: Some(Reference {
                id: id.to_string(),
                revision: revision.to_string(),
                statut,
            }),
            modifie: false,
        }
    }

    pub fn is_catalogue(&self) -> bool {
        self.origine == Origine::Catalogue && self.reference.is_some()
    }

    /// The entry id of an unmodified catalogue copy (the one the drawer's
    /// counter « − n + » drives).
    pub fn counted_id(&self) -> Option<&str> {
        if self.is_catalogue() && !self.modifie {
            self.reference.as_ref().map(|r| r.id.as_str())
        } else {
            None
        }
    }

    pub fn id(&self) -> Option<&str> {
        self.reference
            .as_ref()
            .filter(|_| self.is_catalogue())
            .map(|r| r.id.as_str())
    }

    /// After the user saved the line's form: a catalogue copy whose values
    /// changed becomes « modifié » (it keeps its reference).
    pub fn edited(&mut self, values_changed: bool) {
        if self.is_catalogue() && values_changed {
            self.modifie = true;
        }
    }
}
