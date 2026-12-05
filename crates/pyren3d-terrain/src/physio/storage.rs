//! Where the profile lives (PO decisions 2 and 3): a visitor's profile and
//! an account's profile without consent stay in `localStorage`, never sent;
//! with explicit consent it is a row of `public.profil_physio`. Revoking
//! deletes the row and keeps a local copy. At sign-in, a server row wins;
//! otherwise a local profile is offered for migration, and that offer is
//! the consent prompt.

/// Who is using the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Visitor,
    /// Signed in; `consent_at_ms` when a server row exists.
    Account {
        consent_at_ms: Option<f64>,
    },
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Role::Visitor => "visitor",
            Role::Account {
                consent_at_ms: None,
            } => "account",
            Role::Account { .. } => "account-consent",
        }
    }

    /// Profile data may go over the network only with consent.
    pub fn may_send(self) -> bool {
        matches!(
            self,
            Role::Account {
                consent_at_ms: Some(_)
            }
        )
    }
}

/// Which copy is shown and used by the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Active {
    None,
    Local,
    Server,
}

pub fn active(role: Role, has_local: bool, has_server: bool) -> Active {
    match role {
        Role::Account { .. } if has_server => Active::Server,
        _ if has_local => Active::Local,
        _ => Active::None,
    }
}

/// What « Enregistrer » does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SavePlan {
    /// `localStorage` only; zero network call.
    Local,
    /// Upsert the row with this consent instant (kept when it already
    /// existed, now when just given). The local copy is left untouched.
    Server { consent_at_ms: f64 },
}

/// `consent_checked`: the unchecked box « J'accepte d'enregistrer ces
/// données de santé dans mon compte » was ticked in this form.
pub fn plan_save(role: Role, consent_checked: bool, now_ms: f64) -> SavePlan {
    match role {
        Role::Visitor => SavePlan::Local,
        Role::Account {
            consent_at_ms: Some(at),
        } => SavePlan::Server { consent_at_ms: at },
        Role::Account {
            consent_at_ms: None,
        } if consent_checked => SavePlan::Server {
            consent_at_ms: now_ms,
        },
        Role::Account { .. } => SavePlan::Local,
    }
}

/// After the server row was read at sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    /// The account's profile is used; the local copy stays on the device.
    UseServer,
    /// Offer to store the local profile in the account (consent prompt).
    OfferMigration,
    Nothing,
}

/// `later`: this account already answered « Plus tard » on this device.
pub fn on_sign_in(has_server: bool, has_local: bool, later: bool) -> SignIn {
    if has_server {
        SignIn::UseServer
    } else if has_local && !later {
        SignIn::OfferMigration
    } else {
        SignIn::Nothing
    }
}

/// Revoking consent (one click, then a confirmation): the row is deleted
/// and the profile is written locally, so the device keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RevokePlan {
    pub delete_server_row: bool,
    pub keep_local_copy: bool,
}

pub fn plan_revoke(role: Role) -> Option<RevokePlan> {
    role.may_send().then_some(RevokePlan {
        delete_server_row: true,
        keep_local_copy: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO: Role = Role::Account {
        consent_at_ms: None,
    };
    const YES: Role = Role::Account {
        consent_at_ms: Some(1.0e12),
    };

    #[test]
    fn visitor_and_account_without_consent_stay_local() {
        assert_eq!(plan_save(Role::Visitor, true, 5.0), SavePlan::Local);
        assert_eq!(plan_save(NO, false, 5.0), SavePlan::Local);
        assert!(!Role::Visitor.may_send() && !NO.may_send());
    }

    #[test]
    fn consent_sends_with_its_timestamp() {
        assert_eq!(
            plan_save(NO, true, 5.0),
            SavePlan::Server { consent_at_ms: 5.0 }
        );
        // An existing consent keeps its instant.
        assert_eq!(
            plan_save(YES, false, 5.0),
            SavePlan::Server {
                consent_at_ms: 1.0e12
            }
        );
        assert!(YES.may_send());
    }

    #[test]
    fn sign_in_server_first_then_offer() {
        assert_eq!(on_sign_in(true, true, false), SignIn::UseServer);
        assert_eq!(on_sign_in(false, true, false), SignIn::OfferMigration);
        assert_eq!(on_sign_in(false, true, true), SignIn::Nothing);
        assert_eq!(on_sign_in(false, false, false), SignIn::Nothing);
        assert_eq!(active(YES, true, true), Active::Server);
        assert_eq!(active(NO, true, false), Active::Local);
        assert_eq!(active(Role::Visitor, true, true), Active::Local);
        assert_eq!(active(Role::Visitor, false, false), Active::None);
    }

    #[test]
    fn revoke_deletes_and_keeps_a_local_copy() {
        assert_eq!(
            plan_revoke(YES),
            Some(RevokePlan {
                delete_server_row: true,
                keep_local_copy: true
            })
        );
        assert_eq!(plan_revoke(NO), None);
        assert_eq!(plan_revoke(Role::Visitor), None);
        assert_eq!(Role::Visitor.key(), "visitor");
        assert_eq!(YES.key(), "account-consent");
    }
}
