//! Markup and wording of the account UI (US-13): the account row and the
//! sync offer at the top of the Traces · Photos panel, the sign-in window
//! and its states, and the banner shown when the online space does not
//! answer. Like `track_ui`, the viewer mirrors these strings into the page
//! and routes clicks by `data-action`.

use crate::account::resend_label;

/// What the account row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountLine {
    /// Session being restored.
    Checking,
    SignedOut,
    SignedIn {
        email: String,
        /// `Synchronisé il y a 2 min`, `Synchronisation…`, `Hors connexion`…
        status: String,
        menu_open: bool,
    },
}

/// What sits above the rows of the panel, and the counts the foot needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountPanel {
    /// Account row, sync offer, failure line.
    pub top_html: String,
    pub signed_in: bool,
    /// Imports without an account, tracks and photos together.
    pub local_total: usize,
}

impl AccountPanel {
    /// No account UI: tests and the markup of the panel alone.
    pub fn none() -> Self {
        Self {
            top_html: String::new(),
            signed_in: true,
            local_total: 0,
        }
    }
}

/// `Se connecter pour synchroniser`, in the foot of the panel.
pub fn foot_markup(panel: &AccountPanel) -> String {
    if panel.signed_in || panel.local_total == 0 {
        return String::new();
    }
    let n = panel.local_total;
    let noun = if n == 1 {
        "import local"
    } else {
        "imports locaux"
    };
    format!(
        r#"<p class="tp-foot ac-foot">{n} {noun} · non synchronisés <button type="button" class="tp-link" data-action="acct-signin">Se connecter pour synchroniser</button></p>"#
    )
}

/// `AM` for `antoine.moreaux@…`, `A` for `antoine@…`.
pub fn initials(email: &str) -> String {
    let local = email.split('@').next().unwrap_or("");
    let mut letters: Vec<char> = local
        .split(['.', '_', '-', '+'])
        .filter_map(|part| part.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        letters.push('?');
    }
    letters.into_iter().collect()
}

/// `à l'instant`, `il y a 3 min`, `il y a 2 h`, `il y a 4 j`.
pub fn ago(elapsed_s: f64) -> String {
    let s = elapsed_s.max(0.0);
    if s < 45.0 {
        "à l’instant".to_string()
    } else if s < 3_600.0 {
        format!("il y a {}\u{a0}min", (s / 60.0).round().max(1.0) as u64)
    } else if s < 86_400.0 {
        format!("il y a {}\u{a0}h", (s / 3_600.0).round() as u64)
    } else {
        format!("il y a {}\u{a0}j", (s / 86_400.0).floor() as u64)
    }
}

pub fn account_row_markup(line: &AccountLine) -> String {
    match line {
        AccountLine::Checking => {
            r#"<div class="ac-row"><span class="ac-avatar is-off" aria-hidden="true">…</span><span class="ac-text"><span class="ac-title">Compte</span><span class="ac-sub">Vérification…</span></span></div>"#
                .to_string()
        }
        AccountLine::SignedOut => {
            r#"<div class="ac-row"><span class="ac-avatar is-off" aria-hidden="true"><svg viewBox="0 0 20 20"><circle cx="10" cy="7" r="3.2" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M3.5 17c.8-3.2 3.3-4.8 6.5-4.8s5.7 1.6 6.5 4.8" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg></span><span class="ac-text"><span class="ac-title">Non connecté</span><span class="ac-sub">Imports gardés dans ce navigateur</span></span><button type="button" class="ac-btn is-ghost" data-action="acct-profil" title="Profil coureur, gardé dans ce navigateur">Mon profil</button><button type="button" class="ac-btn" data-action="acct-signin">Se connecter</button></div>"#
                .to_string()
        }
        AccountLine::SignedIn {
            email,
            status,
            menu_open,
        } => {
            let menu = if *menu_open {
                r#"<div class="tp-menu ac-menu" role="menu"><button type="button" role="menuitem" data-action="acct-profil">Mon profil</button><button type="button" role="menuitem" class="is-danger" data-action="acct-signout">Se déconnecter</button></div>"#
            } else {
                ""
            };
            format!(
                r#"<div class="ac-row is-in"><span class="ac-avatar" aria-hidden="true">{ini}</span><span class="ac-text"><span class="ac-title" title="{mail}">{mail}</span><span class="ac-sub" aria-live="polite">{status}</span></span><button type="button" class="tp-more" data-action="acct-menu" aria-haspopup="menu" aria-expanded="{open}" aria-label="Menu du compte">⋯</button>{menu}</div>"#,
                ini = esc(&initials(email)),
                mail = esc(email),
                status = esc(status),
                open = menu_open,
            )
        }
    }
}

/// `2 photos et 1 trace`.
pub fn import_counts(photos: usize, tracks: usize) -> String {
    let photos_text = match photos {
        0 => None,
        1 => Some("1 photo".to_string()),
        n => Some(format!("{n} photos")),
    };
    let tracks_text = match tracks {
        0 => None,
        1 => Some("1 trace".to_string()),
        n => Some(format!("{n} traces")),
    };
    match (photos_text, tracks_text) {
        (Some(p), Some(t)) => format!("{p} et {t}"),
        (Some(p), None) => p,
        (None, Some(t)) => t,
        (None, None) => String::new(),
    }
}

/// « N imports locaux sur cet ordinateur », with « Plus tard » and
/// « Synchroniser (N) ». While it runs: a progress line.
pub fn sync_offer_markup(photos: usize, tracks: usize, progress: Option<(usize, usize)>) -> String {
    let n = photos + tracks;
    if n == 0 {
        return String::new();
    }
    if let Some((done, total)) = progress {
        return format!(
            r#"<div class="ac-offer" role="status"><p class="ac-offer-title">Synchronisation… {done} / {total}</p><p class="ac-offer-text">Les badges « Local » disparaissent au fur et à mesure.</p></div>"#
        );
    }
    let title = if n == 1 {
        "1 import local sur cet ordinateur".to_string()
    } else {
        format!("{n} imports locaux sur cet ordinateur")
    };
    let verb = if n == 1 { "importée" } else { "importées" };
    format!(
        r#"<div class="ac-offer" role="region" aria-label="Synchronisation"><p class="ac-offer-title">{title}</p><p class="ac-offer-text">{} {verb} sans compte. Les ajouter à votre espace en ligne ?</p><div class="ac-offer-actions"><button type="button" class="tp-ghost" data-action="acct-later">Plus tard</button><button type="button" class="ac-primary" data-action="acct-sync">Synchroniser ({n})</button></div></div>"#,
        esc(&import_counts(photos, tracks)),
    )
}

/// Items whose upload failed.
pub fn sync_error_markup(failed: usize) -> String {
    if failed == 0 {
        return String::new();
    }
    let text = if failed == 1 {
        "1 élément n’a pas pu être envoyé.".to_string()
    } else {
        format!("{failed} éléments n’ont pas pu être envoyés.")
    };
    format!(
        r#"<div class="ac-offer is-error" role="alert"><p class="ac-offer-text">{text} <button type="button" class="tp-link" data-action="acct-retry-all">Réessayer</button></p></div>"#
    )
}

/// Banner shown while the online space does not answer.
pub fn service_banner_markup() -> String {
    r#"<p class="sb-text">L’espace en ligne ne répond pas. Le relief et les sommets restent disponibles, ainsi que la copie locale de vos photos et traces.</p><button type="button" class="sb-retry" data-action="acct-retry-service">Réessayer</button>"#
        .to_string()
}

/// Retry button on a row whose upload failed.
pub fn retry_button() -> &'static str {
    r#"<button type="button" class="tp-retry" data-action="sync-retry" title="Réessayer l’envoi">Réessayer</button>"#
}

/// The content of the sign-in window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogView {
    Form {
        email: String,
        error: Option<String>,
        sending: bool,
    },
    Sent {
        email: String,
        resend_in_s: u32,
    },
    Expired,
    Invalid,
    /// `Some(s)`: wait `s` seconds; `None`: the hourly quota.
    RateLimited {
        wait_s: Option<u32>,
    },
    Pause,
    /// Failure that is none of the above.
    Failed,
    ConfirmSignOut {
        local_imports: usize,
    },
}

const ICON_MAIL: &str = r#"<svg class="ad-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="m4 7 8 6 8-6" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>"#;
const ICON_WARN: &str = r#"<svg class="ad-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4 2.8 19.5h18.4Z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M12 10v4.5M12 17v.1" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>"#;
const ICON_CLOCK: &str = r#"<svg class="ad-icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M12 7v5.2l3.2 2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>"#;
const ICON_OUT: &str = r#"<svg class="ad-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M10 4H6.5A1.5 1.5 0 0 0 5 5.5v13A1.5 1.5 0 0 0 6.5 20H10M15 8l4 4-4 4M19 12H9" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
const ICON_PAUSE: &str = r#"<svg class="ad-icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M10 9v6M14 9v6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>"#;

fn card(title: &str, icon: &str, body: &str) -> String {
    format!(
        r#"<div class="ad-card" tabindex="-1" role="dialog" aria-modal="true" aria-labelledby="ad-title"><button type="button" class="ad-x" data-action="auth-close" aria-label="Fermer">×</button>{icon}<h2 id="ad-title" class="ad-title">{title}</h2>{body}</div>"#
    )
}

/// Inner markup of `#auth-dialog` (the dimmed backdrop is the element).
pub fn dialog_markup(view: &DialogView) -> String {
    match view {
        DialogView::Form {
            email,
            error,
            sending,
        } => {
            let err = error
                .as_deref()
                .map(|e| {
                    format!(
                        r#"<p id="ad-error" class="ad-error" role="alert">{}</p>"#,
                        esc(e)
                    )
                })
                .unwrap_or_else(|| {
                    r#"<p id="ad-error" class="ad-error" role="alert" hidden></p>"#.to_string()
                });
            let invalid = if error.is_some() { "true" } else { "false" };
            let (label, disabled) = if *sending {
                ("Envoi…", " disabled")
            } else {
                ("Recevoir le lien", "")
            };
            let body = format!(
                r#"<p class="ad-why">Connectez-vous pour retrouver vos photos et vos traces sur tous vos ordinateurs. Le relief et les sommets restent accessibles sans compte.</p><form class="ad-form" novalidate><label class="ad-label" for="ad-email">Adresse e-mail</label><input id="ad-email" class="ad-input" type="email" name="email" autocomplete="email" inputmode="email" spellcheck="false" autocapitalize="off" value="{}" aria-invalid="{invalid}" aria-describedby="ad-error" />{err}<button type="submit" id="ad-send" class="ad-primary"{disabled}>{label}</button></form><ul class="ad-notes"><li>Lien à usage unique, valable 1 heure.</li><li>Pas de mot de passe.</li><li>Espace personnel : les inscriptions sont fermées.</li></ul><button type="button" class="ad-link" data-action="auth-close">Continuer sans me connecter</button>"#,
                esc(email)
            );
            card("Se connecter", "", &body)
        }
        DialogView::Sent { email, resend_in_s } => {
            let disabled = if *resend_in_s > 0 { " disabled" } else { "" };
            let body = format!(
                r#"<p class="ad-text">Si cette adresse a accès à Pyrénées 3D, un lien de connexion vient d’y être envoyé. Il est valable 1 heure, une seule fois.</p><p class="ad-to">{}</p><div class="ad-actions"><button type="button" id="ad-resend" class="ad-secondary" data-action="auth-resend"{disabled}>{}</button><button type="button" class="ad-link" data-action="auth-change">Changer d’adresse</button></div>"#,
                esc(email),
                esc(&resend_label(*resend_in_s)),
            );
            card("Vérifiez vos e-mails", ICON_MAIL, &body)
        }
        DialogView::Expired => card(
            "Lien expiré ou déjà utilisé",
            ICON_WARN,
            r#"<p class="ad-text">Ce lien de connexion n’est plus valable. Demandez-en un nouveau : il arrive en général en moins d’une minute.</p><div class="ad-actions"><button type="button" class="ad-primary" data-action="auth-new">Recevoir un nouveau lien</button><button type="button" class="ad-link" data-action="auth-close">Continuer sans me connecter</button></div>"#,
        ),
        DialogView::Invalid => card(
            "Lien invalide",
            ICON_WARN,
            r#"<p class="ad-text">Ce lien de connexion est incomplet. Copiez-le en entier ou demandez-en un nouveau.</p><div class="ad-actions"><button type="button" class="ad-primary" data-action="auth-new">Recevoir un nouveau lien</button><button type="button" class="ad-link" data-action="auth-close">Continuer sans me connecter</button></div>"#,
        ),
        DialogView::RateLimited { wait_s } => {
            let (text, button) = match wait_s {
                Some(s) if *s > 0 => (
                    format!(
                        "Un nouveau lien pourra être demandé dans {s}\u{a0}s. Pensez à vérifier le dossier des indésirables."
                    ),
                    format!(
                        "<button type=\"button\" id=\"ad-retry\" class=\"ad-primary\" data-action=\"auth-new\" disabled>Réessayer dans {s}\u{a0}s</button>"
                    ),
                ),
                Some(_) => (
                    "Vous pouvez demander un nouveau lien.".to_string(),
                    r#"<button type="button" id="ad-retry" class="ad-primary" data-action="auth-new">Réessayer</button>"#
                        .to_string(),
                ),
                None => (
                    "Trop de liens demandés. Réessayez dans une heure.".to_string(),
                    String::new(),
                ),
            };
            let body = format!(
                r#"<p class="ad-text" id="ad-wait-text">{text}</p><div class="ad-actions">{button}<button type="button" class="ad-link" data-action="auth-close">Continuer sans me connecter</button></div>"#
            );
            card("Trop de demandes", ICON_CLOCK, &body)
        }
        DialogView::Pause => card(
            "Service en pause",
            ICON_PAUSE,
            r#"<p class="ad-text">L’espace en ligne ne répond pas. Le relief et les sommets restent disponibles, ainsi que la copie locale de vos photos et traces.</p><div class="ad-actions"><button type="button" class="ad-primary" data-action="auth-new">Réessayer</button><button type="button" class="ad-link" data-action="auth-close">Continuer sans me connecter</button></div>"#,
        ),
        DialogView::Failed => card(
            "Envoi impossible",
            ICON_WARN,
            r#"<p class="ad-text">Le lien n’a pas pu être envoyé pour le moment. Réessayez dans quelques minutes.</p><div class="ad-actions"><button type="button" class="ad-primary" data-action="auth-new">Réessayer</button><button type="button" class="ad-link" data-action="auth-close">Continuer sans me connecter</button></div>"#,
        ),
        DialogView::ConfirmSignOut { local_imports } => {
            let tail = match local_imports {
                0 => String::new(),
                1 => " Votre import local jamais synchronisé reste sur cet ordinateur.".to_string(),
                n => format!(
                    " Vos {n} imports locaux jamais synchronisés restent sur cet ordinateur."
                ),
            };
            let body = format!(
                r#"<p class="ad-text">Les copies de vos données synchronisées sont effacées de ce navigateur ; elles restent dans votre espace en ligne.{tail}</p><div class="ad-actions is-row"><button type="button" class="ad-secondary" data-action="auth-signout-cancel">Annuler</button><button type="button" class="ad-danger" data-action="auth-signout-confirm">Se déconnecter</button></div>"#
            );
            card("Se déconnecter ?", ICON_OUT, &body)
        }
    }
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track_store::SyncStatus;

    #[test]
    fn initials_from_the_address() {
        assert_eq!(initials("antoine.moreaux@exemple.fr"), "AM");
        assert_eq!(initials("antoine@exemple.fr"), "A");
        assert_eq!(initials("@x"), "?");
    }

    #[test]
    fn last_sync_wording() {
        assert_eq!(ago(10.0), "à l’instant");
        assert_eq!(ago(60.0), "il y a 1\u{a0}min");
        assert_eq!(ago(7_200.0), "il y a 2\u{a0}h");
        assert_eq!(ago(3.0 * 86_400.0), "il y a 3\u{a0}j");
    }

    #[test]
    fn sent_screen_is_the_neutral_one() {
        let html = dialog_markup(&DialogView::Sent {
            email: "x@exemple.fr".into(),
            resend_in_s: 42,
        });
        assert!(html.contains("Si cette adresse a accès à Pyrénées 3D"));
        assert!(html.contains("Il est valable 1 heure, une seule fois."));
        assert!(html.contains("Renvoyer (0:42)"));
        assert!(html.contains("Changer d’adresse"));
        assert!(html
            .contains(r#"id="ad-resend" class="ad-secondary" data-action="auth-resend" disabled"#));
    }

    #[test]
    fn form_has_the_reminders_and_the_way_out() {
        let html = dialog_markup(&DialogView::Form {
            email: String::new(),
            error: None,
            sending: false,
        });
        for text in [
            "Se connecter",
            "Adresse e-mail",
            "Recevoir le lien",
            "Lien à usage unique, valable 1 heure.",
            "Pas de mot de passe.",
            "les inscriptions sont fermées",
            "Continuer sans me connecter",
        ] {
            assert!(html.contains(text), "{text}");
        }
        assert!(html.contains(r#"autocomplete="email""#));
        let sending = dialog_markup(&DialogView::Form {
            email: "a@b.fr".into(),
            error: Some("Saisissez une adresse e-mail complète".into()),
            sending: true,
        });
        assert!(sending.contains("Envoi…") && sending.contains(" disabled>"));
        assert!(sending.contains("Saisissez une adresse e-mail complète"));
    }

    #[test]
    fn typed_text_is_escaped() {
        let html = dialog_markup(&DialogView::Form {
            email: r#""><script>"#.into(),
            error: None,
            sending: false,
        });
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn confirm_wording_follows_the_local_imports() {
        let none = dialog_markup(&DialogView::ConfirmSignOut { local_imports: 0 });
        assert!(!none.contains("restent sur cet ordinateur"));
        let two = dialog_markup(&DialogView::ConfirmSignOut { local_imports: 2 });
        assert!(
            two.contains("Vos 2 imports locaux jamais synchronisés restent sur cet ordinateur.")
        );
        assert!(two.contains("Annuler") && two.contains("Se déconnecter"));
    }

    #[test]
    fn rate_limit_screens() {
        let wait = dialog_markup(&DialogView::RateLimited { wait_s: Some(42) });
        assert!(wait.contains("dans 42\u{a0}s"));
        let hour = dialog_markup(&DialogView::RateLimited { wait_s: None });
        assert!(hour.contains("Trop de liens demandés. Réessayez dans une heure."));
    }

    #[test]
    fn account_row_and_sync_offer() {
        let out = account_row_markup(&AccountLine::SignedOut);
        assert!(out.contains("Se connecter") && out.contains("acct-signin"));
        // US-25: « Mon profil » for visitors (local profile) and accounts.
        assert!(out.contains(">Mon profil<") && out.contains("acct-profil"));
        let line = AccountLine::SignedIn {
            email: "antoine.moreaux@exemple.fr".into(),
            status: "Synchronisé il y a 1\u{a0}min".into(),
            menu_open: true,
        };
        let html = account_row_markup(&line);
        assert!(html.contains(">AM<") && html.contains("Synchronisé il y a 1"));
        assert!(html.contains("acct-signout"));
        assert!(html.contains(r#"data-action="acct-profil">Mon profil<"#));
        let offer = sync_offer_markup(2, 1, None);
        assert!(offer.contains("3 imports locaux sur cet ordinateur"));
        assert!(offer.contains("2 photos et 1 trace importées sans compte"));
        assert!(offer.contains("Plus tard") && offer.contains("Synchroniser (3)"));
        assert!(sync_offer_markup(0, 0, None).is_empty());
        assert!(sync_offer_markup(2, 1, Some((1, 3))).contains("1 / 3"));
        assert!(service_banner_markup().contains("L’espace en ligne ne répond pas."));
    }

    #[test]
    fn badges_follow_the_sync_status() {
        // A synced element has no badge or pill; the others do.
        assert!(SyncStatus::Synced.badge_markup().is_empty());
        assert!(SyncStatus::Synced.pill_markup().is_empty());
        assert!(SyncStatus::Local.badge_markup().contains("is-local"));
        assert!(SyncStatus::SyncError
            .badge_markup()
            .contains("Échec de synchro"));
        assert!(SyncStatus::PendingSync.pill_markup().contains("is-pending"));
        assert!(sync_error_markup(2).contains("2 éléments n’ont pas pu être envoyés."));
        assert!(retry_button().contains("sync-retry"));
    }

    #[test]
    fn foot_link_only_when_signed_out_with_local_imports() {
        let mut panel = AccountPanel {
            top_html: String::new(),
            signed_in: false,
            local_total: 3,
        };
        let foot = foot_markup(&panel);
        assert!(foot.contains("3 imports locaux · non synchronisés"));
        assert!(foot.contains("Se connecter pour synchroniser"));
        panel.signed_in = true;
        assert!(foot_markup(&panel).is_empty());
        panel.signed_in = false;
        panel.local_total = 0;
        assert!(foot_markup(&panel).is_empty());
    }
}
