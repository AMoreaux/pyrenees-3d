//! Pure logic of the account and the sync (US-13): the e-mail check, the
//! magic-link request and how its failures are read, the view saved while
//! the mail is on its way, sync-status transitions, last-write-wins, the
//! sign-out plan, and the mapping of Supabase rows back to stored records.
//!
//! No network and no DOM here: the viewer drives supabase-js through a small
//! JavaScript bridge (`auth.js`) and feeds the results to these functions.
//!
//! **Conflicts.** A record exists on the server and in the browser with the
//! same UUID. The copy with the larger `updated_at` wins
//! ([`last_write_wins`]); a tie means they are the same version. The server
//! stamps `updated_at` itself on every write (trigger), so after a push the
//! browser copy takes the server's value and the two compare equal. A browser
//! edit made while offline carries the browser's clock and can therefore lose
//! to, or beat, an edit from another computer by that clock's error: with one
//! user and two computers this is accepted. The « Ignorer / Remplacer /
//! Garder les deux » chooser is for the first import of a same file (US-14).

use serde::{Deserialize, Serialize};

use crate::ground::CameraMode;
use serde_json::Value;

use crate::photo_store::{PhotoSource, PlacementSource, StoredPhoto, STORED_PHOTO_VERSION};
use crate::tileindex::Wgs84Bounds;
use crate::track::TrackStats;
use crate::track_store::{
    bbox_of, point_times_from_json, StoredTrack, SyncStatus, TrackSource, STORED_TRACK_VERSION,
};

// ---------------------------------------------------------------------------
// Sync status transitions

impl SyncStatus {
    /// Status of a record just imported: waiting for upload when the account
    /// can take it now, `Local` otherwise (signed out or offline).
    pub fn for_new_import(can_sync_now: bool) -> Self {
        if can_sync_now {
            SyncStatus::PendingSync
        } else {
            SyncStatus::Local
        }
    }

    /// After the user changes a record. A local import stays local (it is
    /// offered for upload later); every other record now differs from the
    /// server and waits for an upload.
    pub fn after_edit(self) -> Self {
        match self {
            SyncStatus::Local => SyncStatus::Local,
            _ => SyncStatus::PendingSync,
        }
    }

    /// An upload starts. A synced record has nothing to upload.
    pub fn start_upload(self) -> Self {
        match self {
            SyncStatus::Synced => SyncStatus::Synced,
            _ => SyncStatus::PendingSync,
        }
    }

    /// An upload ends. Only a record that was uploading changes.
    pub fn finish_upload(self, ok: bool) -> Self {
        match (self, ok) {
            (SyncStatus::PendingSync, true) => SyncStatus::Synced,
            (SyncStatus::PendingSync, false) => SyncStatus::SyncError,
            (other, _) => other,
        }
    }

    /// Sign-out: the synced copies are dropped (`None`); everything else
    /// stays in this browser as a plain local import.
    pub fn after_sign_out(self) -> Option<Self> {
        match self {
            SyncStatus::Synced => None,
            _ => Some(SyncStatus::Local),
        }
    }

    /// Imported without an account and never sent: the sync offer counts it.
    pub fn is_local_import(self) -> bool {
        self == SyncStatus::Local
    }
}

/// A record already on the server can only be changed or deleted while
/// signed in. Local, pending and failed ones can always be edited here.
pub fn can_modify(sync: SyncStatus, signed_in: bool) -> bool {
    signed_in || sync != SyncStatus::Synced
}

/// Family photos are readable by everyone, but only the owner (when signed
/// in) may change or delete a photo that already lives on the server. A
/// photo without an `owner` is a local import of this browser.
pub fn can_modify_photo(
    sync: SyncStatus,
    signed_in: bool,
    photo_owner: Option<&str>,
    current_uid: Option<&str>,
) -> bool {
    if let Some(owner) = photo_owner {
        if current_uid != Some(owner) {
            return false;
        }
    }
    can_modify(sync, signed_in)
}

/// What sign-out does to the records of this browser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignOutPlan {
    /// Synced copies: removed from IndexedDB.
    pub drop_ids: Vec<String>,
    /// Everything else: kept, as `Local`.
    pub keep_ids: Vec<String>,
}

pub fn plan_sign_out<'a>(items: impl IntoIterator<Item = (&'a str, SyncStatus)>) -> SignOutPlan {
    let mut plan = SignOutPlan::default();
    for (id, sync) in items {
        match sync.after_sign_out() {
            None => plan.drop_ids.push(id.to_string()),
            Some(_) => plan.keep_ids.push(id.to_string()),
        }
    }
    plan
}

// ---------------------------------------------------------------------------
// Last write wins

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Winner {
    Local,
    Server,
    /// Same version on both sides.
    Same,
}

/// Compares `updated_at` (ms since the epoch). Half a millisecond is the
/// tolerance for a timestamp that went through JSON.
pub fn last_write_wins(local_updated_ms: f64, server_updated_ms: f64) -> Winner {
    let delta = local_updated_ms - server_updated_ms;
    if delta.abs() < 0.5 {
        Winner::Same
    } else if delta > 0.0 {
        Winner::Local
    } else {
        Winner::Server
    }
}

/// What the pull does with one server row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullAction {
    /// Not in this browser: add it, `Synced`.
    AddServer,
    /// The server copy is newer: replace the browser copy, `Synced`.
    TakeServer,
    /// Identical: just mark it `Synced`.
    MarkSynced,
    /// The browser copy is newer: keep it and upload it.
    KeepLocalAndPush,
}

pub fn pull_decision(local_updated_ms: Option<f64>, server_updated_ms: f64) -> PullAction {
    match local_updated_ms {
        None => PullAction::AddServer,
        Some(local) => match last_write_wins(local, server_updated_ms) {
            Winner::Server => PullAction::TakeServer,
            Winner::Same => PullAction::MarkSynced,
            Winner::Local => PullAction::KeepLocalAndPush,
        },
    }
}

/// Browser copies that were synced but are gone from the server (deleted on
/// another computer): they leave this browser too. Anything not `Synced`
/// is kept: it has not been uploaded, or is waiting to be.
pub fn removed_on_server<'a>(
    local: impl IntoIterator<Item = (&'a str, SyncStatus)>,
    server_ids: &[String],
) -> Vec<String> {
    local
        .into_iter()
        .filter(|(id, sync)| *sync == SyncStatus::Synced && !server_ids.iter().any(|s| s == id))
        .map(|(id, _)| id.to_string())
        .collect()
}

// ---------------------------------------------------------------------------
// Sync offer banner

/// « Plus tard » hides the offer for a day.
pub const SYNC_LATER_MS: f64 = 24.0 * 3_600_000.0;
pub const SYNC_LATER_KEY: &str = "pyren3d.syncLater";
pub const LAST_SYNC_KEY: &str = "pyren3d.lastSync";
pub const AUTH_EMAIL_KEY: &str = "pyren3d.authEmail";

/// Show the « N imports locaux » banner: there are local imports and
/// « Plus tard » was not pressed in the last 24 hours.
pub fn should_offer_sync(local_imports: usize, dismissed_at_ms: Option<f64>, now_ms: f64) -> bool {
    if local_imports == 0 {
        return false;
    }
    match dismissed_at_ms {
        None => true,
        Some(at) => now_ms < at || now_ms - at >= SYNC_LATER_MS,
    }
}

// ---------------------------------------------------------------------------
// Magic link request

/// Smallest address check that is worth doing before a network call.
pub fn validate_email(input: &str) -> Result<String, &'static str> {
    const MESSAGE: &str = "Saisissez une adresse e-mail complète";
    let email = input.trim();
    if email.is_empty() || email.len() > 254 || email.chars().any(|c| c.is_whitespace()) {
        return Err(MESSAGE);
    }
    let (local, domain) = email.split_once('@').ok_or(MESSAGE)?;
    if local.is_empty() || local.len() > 64 || domain.contains('@') {
        return Err(MESSAGE);
    }
    let labels: Vec<&str> = domain.split('.').collect();
    let tld_ok = labels.last().is_some_and(|tld| tld.len() >= 2);
    if labels.len() < 2 || labels.iter().any(|l| l.is_empty()) || !tld_ok {
        return Err(MESSAGE);
    }
    Ok(email.to_string())
}

/// Where the link brings the user back: the page itself.
pub fn redirect_url(origin: &str) -> String {
    format!("{}/", origin.trim_end_matches('/'))
}

/// The arguments of supabase-js `signInWithOtp`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtpRequest {
    pub email: String,
    /// Always `false`: sign-ups are closed, no account is made on the fly.
    pub should_create_user: bool,
    pub email_redirect_to: String,
}

impl OtpRequest {
    pub fn new(email: &str, origin: &str) -> Self {
        Self {
            email: email.trim().to_string(),
            should_create_user: false,
            email_redirect_to: redirect_url(origin),
        }
    }

    /// `{ email, options: { shouldCreateUser, emailRedirectTo } }`.
    pub fn to_json(&self) -> String {
        serde_json::json!({
            "email": self.email,
            "options": {
                "shouldCreateUser": self.should_create_user,
                "emailRedirectTo": self.email_redirect_to,
            }
        })
        .to_string()
    }
}

/// An error from the bridge: what supabase-js or the network reported.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AuthFailure {
    #[serde(default)]
    pub status: Option<u16>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub message: String,
    /// `fetch` itself failed: offline, DNS, CORS error of a paused project.
    #[serde(default)]
    pub network: bool,
}

/// What the dialog shows after a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtpOutcome {
    /// « Vérifiez vos e-mails ». Also the answer for an unknown address.
    Sent,
    /// The same user asked less than a minute ago.
    WaitSeconds(u32),
    /// The e-mail quota (about 2 per hour on the built-in SMTP) is used up.
    HourlyLimit,
    /// The service does not answer: paused project, offline.
    Unreachable,
    /// Anything else.
    Failed,
}

/// Reads a failed `signInWithOtp`. An address without an account (sign-ups
/// closed) and an address the built-in SMTP refuses (not a member of the
/// organisation) both read as [`OtpOutcome::Sent`]: nothing on screen says
/// which addresses have access.
pub fn classify_otp_failure(failure: &AuthFailure) -> OtpOutcome {
    let code = failure.code.as_deref().unwrap_or("");
    let message = failure.message.to_lowercase();
    if failure.network {
        return OtpOutcome::Unreachable;
    }
    let unknown_address = matches!(
        code,
        "otp_disabled" | "user_not_found" | "signup_disabled" | "email_address_not_authorized"
    ) || message.contains("signups not allowed")
        || message.contains("signup is disabled")
        || message.contains("user not found")
        || message.contains("not authorized");
    if unknown_address {
        return OtpOutcome::Sent;
    }
    if failure.status == Some(429)
        || code == "over_email_send_rate_limit"
        || code == "over_request_rate_limit"
        || message.contains("rate limit")
    {
        return match seconds_in(&message) {
            Some(s) if !message.contains("rate limit exceeded") => OtpOutcome::WaitSeconds(s),
            _ => OtpOutcome::HourlyLimit,
        };
    }
    if matches!(failure.status, Some(502 | 503 | 504 | 520..=540)) {
        return OtpOutcome::Unreachable;
    }
    OtpOutcome::Failed
}

/// `… you can only request this after 43 seconds.`
fn seconds_in(message: &str) -> Option<u32> {
    let words: Vec<&str> = message.split_whitespace().collect();
    words
        .windows(2)
        .find(|w| w[1].starts_with("second"))
        .and_then(|w| w[0].parse().ok())
}

/// Resend and « Trop de demandes » wait one minute by default.
pub const RESEND_SECONDS: u32 = 60;

/// `Renvoyer (0:42)`, or `Renvoyer` once the wait is over.
pub fn resend_label(remaining_s: u32) -> String {
    if remaining_s == 0 {
        "Renvoyer".to_string()
    } else {
        format!("Renvoyer ({}:{:02})", remaining_s / 60, remaining_s % 60)
    }
}

// ---------------------------------------------------------------------------
// The link that comes back

/// What the page address says about a returning magic link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkReturn {
    /// Nothing to do.
    None,
    /// `?token_hash=…&type=…`: verify it with `verifyOtp`.
    TokenHash { token_hash: String, kind: String },
    /// `#access_token=…&refresh_token=…` left by the default template.
    Session {
        access_token: String,
        refresh_token: String,
    },
    /// `#error=…&error_code=otp_expired`: the link is no longer valid.
    Expired,
    /// A callback that is cut or altered.
    Invalid,
}

/// Reads `location.search` and `location.hash`.
pub fn read_link_return(search: &str, hash: &str) -> LinkReturn {
    let query = parse_params(search.trim_start_matches('?'));
    let fragment = parse_params(hash.trim_start_matches('#'));
    let get = |params: &[(String, String)], key: &str| {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    };
    if let Some(code) = get(&fragment, "error_code").or_else(|| get(&query, "error_code")) {
        return match code.as_str() {
            "otp_expired" | "otp_already_used" => LinkReturn::Expired,
            _ => LinkReturn::Invalid,
        };
    }
    if get(&fragment, "error").is_some() || get(&query, "error").is_some() {
        return LinkReturn::Invalid;
    }
    if query.iter().any(|(k, _)| k == "token_hash") {
        return match (get(&query, "token_hash"), get(&query, "type")) {
            (Some(token_hash), Some(kind))
                if !token_hash.is_empty()
                    && matches!(kind.as_str(), "email" | "magiclink" | "signup") =>
            {
                LinkReturn::TokenHash { token_hash, kind }
            }
            _ => LinkReturn::Invalid,
        };
    }
    match (
        get(&fragment, "access_token"),
        get(&fragment, "refresh_token"),
    ) {
        (Some(access_token), Some(refresh_token)) => LinkReturn::Session {
            access_token,
            refresh_token,
        },
        (Some(_), None) | (None, Some(_)) => LinkReturn::Invalid,
        (None, None) => LinkReturn::None,
    }
}

fn parse_params(text: &str) -> Vec<(String, String)> {
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(b) => {
                        out.push(b);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// View saved while the mail is on its way

pub const VIEW_KEY: &str = "pyren3d.authView";
/// Same lifetime as the link.
pub const VIEW_TTL_MS: f64 = 3_600_000.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedCard {
    /// `summit`, `track` or `photo`.
    pub kind: String,
    pub id: String,
}

/// Camera, mode, panel and open card, restored after the link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedView {
    pub saved_at_ms: f64,
    /// Viewer frame, metres.
    pub position: [f32; 3],
    pub heading_deg: f32,
    pub pitch_deg: f32,
    pub fov_deg: f32,
    /// On foot. Kept next to `mode` so a view saved by this version still
    /// reads in an older one.
    pub ground: bool,
    /// `carte`, `vol` or `sol` (US-16). Views saved before US-16 have none:
    /// see [`SavedView::camera_mode`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    pub panel_open: bool,
    /// `tracks` or `photos`.
    pub panel_tab: String,
    pub card: Option<SavedCard>,
}

impl SavedView {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Mode to restore. A view saved before US-16 has no `mode`: it was a
    /// free-flight pose (`ground: false`, possibly looking above the horizon)
    /// or a walk (`ground: true`), and is restored as exactly that. An
    /// unknown `mode` falls back the same way.
    pub fn camera_mode(&self) -> CameraMode {
        self.mode
            .as_deref()
            .and_then(CameraMode::parse)
            .unwrap_or(if self.ground {
                CameraMode::Ground
            } else {
                CameraMode::Flight
            })
    }
}

/// The saved view, when it is readable, sane and under an hour old.
pub fn restore_view(json: &str, now_ms: f64) -> Option<SavedView> {
    let view: SavedView = serde_json::from_str(json).ok()?;
    let age = now_ms - view.saved_at_ms;
    let finite = view.position.iter().all(|v| v.is_finite())
        && view.heading_deg.is_finite()
        && view.pitch_deg.is_finite()
        && view.fov_deg.is_finite();
    // A clock that went back a little is tolerated; a view from the future is not.
    (finite && (-60_000.0..=VIEW_TTL_MS).contains(&age)).then_some(view)
}

// ---------------------------------------------------------------------------
// Storage paths

/// True when `path` is a Storage object key we may request: a relative
/// `<folder>/…` path, without `..` or other traversal.
pub fn safe_storage_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.ends_with('/') || path.contains('\\') {
        return false;
    }
    let mut parts = path.split('/');
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || first == "." || first == ".." {
        return false;
    }
    let mut rest = 0;
    for part in parts {
        if part.is_empty() || part == "." || part == ".." {
            return false;
        }
        rest += 1;
    }
    rest >= 1
}

/// True when `path` is inside the folder `<owner>/`, the rule write
/// policies and the check constraint on `public.photos` enforce.
pub fn path_in_owner_folder(owner: &str, path: &str) -> bool {
    !owner.is_empty()
        && !owner.contains('/')
        && path
            .strip_prefix(owner)
            .is_some_and(|rest| rest.starts_with('/'))
        && safe_storage_path(path)
}

// ---------------------------------------------------------------------------
// Timestamps

/// `2026-12-01T10:20:30.123456+00:00` (or `Z`, or `+02`) to milliseconds
/// since the epoch.
pub fn parse_timestamp_ms(text: &str) -> Option<f64> {
    let text = text.trim().replace(' ', "T");
    let (date, time) = text.split_once('T')?;
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || d.next().is_some() {
        return None;
    }
    let (clock, offset_s) = split_offset(time)?;
    let mut t = clock.split(':');
    let hour: i64 = t.next()?.parse().ok()?;
    let minute: i64 = t.next()?.parse().ok()?;
    let seconds: f64 = t.next().unwrap_or("0").parse().ok()?;
    if hour > 23 || minute > 59 || !(0.0..61.0).contains(&seconds) {
        return None;
    }
    // Days from civil (Howard Hinnant).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hour * 3_600 + minute * 60 - offset_s;
    Some(secs as f64 * 1000.0 + seconds * 1000.0)
}

/// Splits `10:20:30.5+02:00` into the clock and the offset in seconds.
fn split_offset(time: &str) -> Option<(&str, i64)> {
    if let Some(clock) = time.strip_suffix('Z') {
        return Some((clock, 0));
    }
    let at = time.rfind(['+', '-'])?;
    if at == 0 {
        return None;
    }
    let (clock, offset) = time.split_at(at);
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let mut parts = offset[1..].split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next().unwrap_or("0").parse().ok()?;
    Some((clock, sign * (h * 3_600 + m * 60)))
}

// ---------------------------------------------------------------------------
// Server rows to stored records

fn text(row: &Value, key: &str) -> Option<String> {
    row.get(key)?.as_str().map(str::to_string)
}

fn number(row: &Value, key: &str) -> Option<f64> {
    row.get(key)?.as_f64()
}

fn count(row: &Value, key: &str) -> u32 {
    row.get(key)
        .and_then(Value::as_u64)
        .map_or(0, |n| n.min(u64::from(u32::MAX)) as u32)
}

impl StoredTrack {
    /// A `public.tracks` row (as PostgREST returns it) as a browser record,
    /// `Synced`. `None` for a row without geometry or a readable id.
    pub fn from_server_row(row: &Value) -> Option<StoredTrack> {
        let id = text(row, "id")?;
        let coordinates = row.get("geometry")?.get("coordinates")?.as_array()?;
        let parts: Vec<Vec<[f64; 2]>> = coordinates
            .iter()
            .filter_map(|part| {
                let points: Vec<[f64; 2]> = part
                    .as_array()?
                    .iter()
                    .filter_map(|p| {
                        let p = p.as_array()?;
                        Some([p.first()?.as_f64()?, p.get(1)?.as_f64()?])
                    })
                    .collect();
                (!points.is_empty()).then_some(points)
            })
            .collect();
        if parts.is_empty() {
            return None;
        }
        let fallback = bbox_of(&parts);
        let bbox = match (
            number(row, "bbox_west"),
            number(row, "bbox_south"),
            number(row, "bbox_east"),
            number(row, "bbox_north"),
        ) {
            (Some(west), Some(south), Some(east), Some(north)) => Wgs84Bounds {
                west,
                south,
                east,
                north,
            },
            _ => fallback,
        };
        let part_times = point_times_from_json(row.get("point_times"), &parts);
        let elevation_source = text(row, "elevation_source").unwrap_or_else(|| "dem".into());
        let created = text(row, "created_at").and_then(|t| parse_timestamp_ms(&t))?;
        let updated = text(row, "updated_at")
            .and_then(|t| parse_timestamp_ms(&t))
            .unwrap_or(created);
        Some(StoredTrack {
            version: STORED_TRACK_VERSION,
            id,
            name: text(row, "name").unwrap_or_default(),
            source: if text(row, "source").as_deref() == Some("strava") {
                TrackSource::Strava
            } else {
                TrackSource::Gpx
            },
            original_filename: text(row, "original_filename").unwrap_or_default(),
            color: text(row, "color").unwrap_or_else(|| "#F0509B".into()),
            visible: row.get("visible").and_then(Value::as_bool).unwrap_or(true),
            sync: SyncStatus::Synced,
            created_at_ms: created,
            updated_at_ms: updated,
            parts,
            part_times,
            stats: TrackStats {
                distance_m: number(row, "distance_m").unwrap_or(0.0),
                ascent_m: number(row, "ascent_m").unwrap_or(0.0),
                descent_m: number(row, "descent_m").unwrap_or(0.0),
                min_ele_m: number(row, "min_ele_m").unwrap_or(0.0),
                max_ele_m: number(row, "max_ele_m").unwrap_or(0.0),
            },
            has_gpx_elevation: elevation_source == "gpx",
            elevation_source,
            clipped: row.get("clipped").and_then(Value::as_bool).unwrap_or(false),
            outside_m: number(row, "outside_m").unwrap_or(0.0),
            raw_point_count: count(row, "raw_point_count"),
            point_count: count(row, "point_count"),
            segment_count: count(row, "segment_count"),
            duration_s: number(row, "duration_s"),
            bbox,
            ghost: false,
            fingerprint: None,
        })
    }
}

impl StoredPhoto {
    /// A `public.photos` row as a browser record, `Synced`. The time of the
    /// shot comes back in UTC (`timestamptz`), so a photo pulled from another
    /// computer shows UTC where the camera's local time was sent.
    pub fn from_server_row(row: &Value) -> Option<StoredPhoto> {
        let id = text(row, "id")?;
        let created = text(row, "created_at").and_then(|t| parse_timestamp_ms(&t))?;
        let updated = text(row, "updated_at")
            .and_then(|t| parse_timestamp_ms(&t))
            .unwrap_or(created);
        let (taken_at, taken_offset) = match text(row, "taken_at") {
            Some(t) if t.len() >= 19 => {
                let local = t[..19].replace(' ', "T");
                let rest = &t[19..];
                let offset = rest
                    .find(['Z', '+', '-'])
                    .map(|at| rest[at..].to_string())
                    .filter(|o| !o.is_empty());
                (Some(local), offset)
            }
            _ => (None, None),
        };
        let placement = text(row, "placement_source").and_then(|s| match s.as_str() {
            "exif" => Some(PlacementSource::Exif),
            "manual" => Some(PlacementSource::Manual),
            "google_photos" => Some(PlacementSource::GooglePhotos),
            _ => None,
        });
        Some(StoredPhoto {
            version: STORED_PHOTO_VERSION,
            id,
            owner: text(row, "owner"),
            file_name: text(row, "file_name").unwrap_or_default(),
            mime_type: text(row, "mime_type").unwrap_or_else(|| "image/jpeg".into()),
            size_bytes: row.get("size_bytes").and_then(Value::as_u64).unwrap_or(0),
            width: count(row, "width"),
            height: count(row, "height"),
            taken_at,
            taken_offset,
            lon: number(row, "lon"),
            lat: number(row, "lat"),
            alt_m: number(row, "alt"),
            placement_source: placement,
            near_summit_osm_id: row.get("near_summit_osm_id").and_then(Value::as_u64),
            source: if text(row, "source").as_deref() == Some("google_photos") {
                PhotoSource::GooglePhotos
            } else {
                PhotoSource::Upload
            },
            sync: SyncStatus::Synced,
            created_at_ms: created,
            updated_at_ms: updated,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UID: &str = "0b6f9a52-1c2d-4e3f-8a4b-5c6d7e8f9a0b";

    fn failure(status: u16, code: &str, message: &str) -> AuthFailure {
        AuthFailure {
            status: Some(status),
            code: Some(code.into()),
            message: message.into(),
            network: false,
        }
    }

    #[test]
    fn otp_request_never_creates_users_and_redirects_to_the_app() {
        let request = OtpRequest::new("  antoine@exemple.fr ", "https://pyrenees-3d.vercel.app");
        assert!(!request.should_create_user);
        assert_eq!(request.email, "antoine@exemple.fr");
        assert_eq!(request.email_redirect_to, "https://pyrenees-3d.vercel.app/");
        let json: Value = serde_json::from_str(&request.to_json()).unwrap();
        assert_eq!(json["email"], "antoine@exemple.fr");
        assert_eq!(json["options"]["shouldCreateUser"], false);
        assert_eq!(
            json["options"]["emailRedirectTo"],
            "https://pyrenees-3d.vercel.app/"
        );
        assert_eq!(
            redirect_url("http://localhost:8080/"),
            "http://localhost:8080/"
        );
    }

    #[test]
    fn malformed_addresses_are_refused_before_any_request() {
        for bad in [
            "",
            "   ",
            "antoine",
            "a@b",
            "@exemple.fr",
            "a@@exemple.fr",
            "a b@exemple.fr",
            "a@exemple.",
            "a@.fr",
            "a@exemple.f",
        ] {
            assert_eq!(
                validate_email(bad),
                Err("Saisissez une adresse e-mail complète"),
                "{bad:?}"
            );
        }
        assert_eq!(
            validate_email(" a.b+c@mail.exemple.fr "),
            Ok("a.b+c@mail.exemple.fr".into())
        );
    }

    #[test]
    fn a_user_not_found_failure_reads_as_sent() {
        let sent = OtpOutcome::Sent;
        assert_eq!(
            classify_otp_failure(&failure(422, "otp_disabled", "Signups not allowed for otp")),
            sent
        );
        assert_eq!(
            classify_otp_failure(&failure(400, "", "Signups not allowed for otp")),
            sent
        );
        assert_eq!(
            classify_otp_failure(&failure(400, "user_not_found", "User not found")),
            sent
        );
        // The built-in SMTP refusing a non-member address says nothing either.
        assert_eq!(
            classify_otp_failure(&failure(
                400,
                "email_address_not_authorized",
                "Email address not authorized"
            )),
            sent
        );
    }

    #[test]
    fn rate_limits_and_outages_are_told_apart() {
        assert_eq!(
            classify_otp_failure(&failure(
                429,
                "over_email_send_rate_limit",
                "For security purposes, you can only request this after 43 seconds."
            )),
            OtpOutcome::WaitSeconds(43)
        );
        assert_eq!(
            classify_otp_failure(&failure(
                429,
                "over_email_send_rate_limit",
                "email rate limit exceeded"
            )),
            OtpOutcome::HourlyLimit
        );
        assert_eq!(
            classify_otp_failure(&AuthFailure {
                network: true,
                ..Default::default()
            }),
            OtpOutcome::Unreachable
        );
        assert_eq!(
            classify_otp_failure(&failure(540, "", "project paused")),
            OtpOutcome::Unreachable
        );
        assert_eq!(
            classify_otp_failure(&failure(500, "unexpected_failure", "boom")),
            OtpOutcome::Failed
        );
    }

    #[test]
    fn resend_countdown_label() {
        assert_eq!(resend_label(60), "Renvoyer (1:00)");
        assert_eq!(resend_label(42), "Renvoyer (0:42)");
        assert_eq!(resend_label(0), "Renvoyer");
    }

    #[test]
    fn link_return_is_read_from_the_address() {
        assert_eq!(read_link_return("", ""), LinkReturn::None);
        assert_eq!(
            read_link_return("?foo=1", "#cam=0.6,42.7,4100,185,-10"),
            LinkReturn::None
        );
        assert_eq!(
            read_link_return("?token_hash=abc123&type=email", ""),
            LinkReturn::TokenHash {
                token_hash: "abc123".into(),
                kind: "email".into()
            }
        );
        assert_eq!(
            read_link_return("?token_hash=abc123", ""),
            LinkReturn::Invalid
        );
        assert_eq!(
            read_link_return("?token_hash=&type=email", ""),
            LinkReturn::Invalid
        );
        assert_eq!(
            read_link_return("?token_hash=x&type=recovery", ""),
            LinkReturn::Invalid
        );
        assert_eq!(
            read_link_return("", "#access_token=a%2Eb&refresh_token=r&type=magiclink"),
            LinkReturn::Session {
                access_token: "a.b".into(),
                refresh_token: "r".into()
            }
        );
        assert_eq!(read_link_return("", "#access_token=a"), LinkReturn::Invalid);
        assert_eq!(
            read_link_return("", "#error=access_denied&error_code=otp_expired&error_description=Email+link+is+invalid+or+has+expired"),
            LinkReturn::Expired
        );
        assert_eq!(
            read_link_return("?error=server_error", ""),
            LinkReturn::Invalid
        );
    }

    fn view(saved_at_ms: f64) -> SavedView {
        SavedView {
            saved_at_ms,
            position: [100.0, 4100.0, -200.0],
            heading_deg: 185.0,
            pitch_deg: -10.0,
            fov_deg: 55.0,
            ground: false,
            mode: Some("carte".into()),
            panel_open: true,
            panel_tab: "photos".into(),
            card: Some(SavedCard {
                kind: "summit".into(),
                id: "4002741".into(),
            }),
        }
    }

    #[test]
    fn saved_view_round_trips_within_an_hour_and_expires_after() {
        let json = view(1_000_000.0).to_json();
        assert_eq!(
            restore_view(&json, 1_000_000.0 + 59.0 * 60_000.0),
            Some(view(1_000_000.0))
        );
        assert_eq!(
            restore_view(&json, 1_000_000.0 + VIEW_TTL_MS),
            Some(view(1_000_000.0))
        );
        assert_eq!(restore_view(&json, 1_000_000.0 + VIEW_TTL_MS + 1.0), None);
        // A view from the future is refused, a small clock step back is not.
        assert_eq!(restore_view(&json, 1_000_000.0 - 120_000.0), None);
        assert!(restore_view(&json, 1_000_000.0 - 10_000.0).is_some());
        assert_eq!(restore_view("not json", 0.0), None);
        assert_eq!(restore_view("{}", 0.0), None);
    }

    /// US-16: a Map view comes back as Map; a view saved before US-16 (no
    /// `mode`) keeps its meaning, flight or walk.
    #[test]
    fn saved_view_mode_is_compatible_with_older_views() {
        let map = view(1_000.0);
        let json = map.to_json();
        assert!(json.contains(r#""mode":"carte""#), "{json}");
        let back = restore_view(&json, 2_000.0).expect("view");
        assert_eq!(back.camera_mode(), CameraMode::Map);
        let mut old: serde_json::Value = serde_json::from_str(&json).unwrap();
        old.as_object_mut().unwrap().remove("mode");
        let flight = restore_view(&old.to_string(), 2_000.0).expect("old view");
        assert_eq!(flight.mode, None);
        assert_eq!(flight.camera_mode(), CameraMode::Flight);
        old["ground"] = serde_json::Value::Bool(true);
        let walk = restore_view(&old.to_string(), 2_000.0).expect("old view");
        assert_eq!(walk.camera_mode(), CameraMode::Ground);
        let mut odd = map.clone();
        odd.mode = Some("sous-marin".into());
        assert_eq!(odd.camera_mode(), CameraMode::Flight);
    }

    #[test]
    fn last_write_wins_on_updated_at() {
        assert_eq!(last_write_wins(2_000.0, 1_000.0), Winner::Local);
        assert_eq!(last_write_wins(1_000.0, 2_000.0), Winner::Server);
        assert_eq!(last_write_wins(1_000.0, 1_000.2), Winner::Same);
        assert_eq!(pull_decision(None, 5.0), PullAction::AddServer);
        assert_eq!(
            pull_decision(Some(1_000.0), 2_000.0),
            PullAction::TakeServer
        );
        assert_eq!(
            pull_decision(Some(2_000.0), 2_000.0),
            PullAction::MarkSynced
        );
        assert_eq!(
            pull_decision(Some(3_000.0), 2_000.0),
            PullAction::KeepLocalAndPush
        );
    }

    #[test]
    fn records_deleted_elsewhere_leave_only_when_they_were_synced() {
        let local = [
            ("a", SyncStatus::Synced),
            ("b", SyncStatus::Local),
            ("c", SyncStatus::PendingSync),
            ("d", SyncStatus::Synced),
            ("e", SyncStatus::SyncError),
        ];
        let gone = removed_on_server(local, &["d".to_string()]);
        assert_eq!(gone, vec!["a".to_string()]);
    }

    #[test]
    fn storage_paths_stay_in_the_owner_folder() {
        assert!(path_in_owner_folder(UID, &format!("{UID}/p1.jpg")));
        assert!(path_in_owner_folder(UID, &format!("{UID}/p1_thumb.jpg")));
        assert!(!path_in_owner_folder(UID, "other/p1.jpg"));
        assert!(!path_in_owner_folder(UID, &format!("{UID}x/p1.jpg")));
        assert!(!path_in_owner_folder(UID, &format!("{UID}/../x.jpg")));
        assert!(!path_in_owner_folder("", "/p1.jpg"));
        assert!(safe_storage_path(&format!("{UID}/p1.jpg")));
        assert!(safe_storage_path(&format!("{UID}/p1_thumb.jpg")));
        assert!(!safe_storage_path("p1.jpg"));
        assert!(!safe_storage_path("/abs/p1.jpg"));
        assert!(!safe_storage_path("uid/../p1.jpg"));
        assert!(!safe_storage_path("uid//p1.jpg"));
        assert!(!safe_storage_path(""));
    }

    #[test]
    fn only_the_owner_can_change_a_family_photo() {
        assert!(!can_modify_photo(
            SyncStatus::Synced,
            true,
            Some(UID),
            Some("someone-else")
        ));
        assert!(can_modify_photo(
            SyncStatus::Synced,
            true,
            Some(UID),
            Some(UID)
        ));
        assert!(!can_modify_photo(
            SyncStatus::Synced,
            false,
            Some(UID),
            None
        ));
        // A local import has no owner yet: the existing sync rule applies.
        assert!(can_modify_photo(SyncStatus::Local, false, None, None));
    }

    #[test]
    fn sign_out_keeps_local_imports_and_drops_synced_copies() {
        let plan = plan_sign_out([
            ("t1", SyncStatus::Synced),
            ("t2", SyncStatus::Local),
            ("p1", SyncStatus::PendingSync),
            ("p2", SyncStatus::SyncError),
            ("p3", SyncStatus::Synced),
        ]);
        assert_eq!(plan.drop_ids, vec!["t1".to_string(), "p3".to_string()]);
        assert_eq!(
            plan.keep_ids,
            vec!["t2".to_string(), "p1".to_string(), "p2".to_string()]
        );
        assert_eq!(SyncStatus::Synced.after_sign_out(), None);
        for s in [
            SyncStatus::Local,
            SyncStatus::PendingSync,
            SyncStatus::SyncError,
        ] {
            assert_eq!(s.after_sign_out(), Some(SyncStatus::Local));
        }
    }

    #[test]
    fn sync_status_transitions() {
        use SyncStatus::*;
        assert_eq!(SyncStatus::for_new_import(false), Local);
        assert_eq!(SyncStatus::for_new_import(true), PendingSync);
        // Editing: local stays local, everything else waits for an upload.
        assert_eq!(Local.after_edit(), Local);
        assert_eq!(Synced.after_edit(), PendingSync);
        assert_eq!(SyncError.after_edit(), PendingSync);
        // Uploading.
        assert_eq!(Local.start_upload(), PendingSync);
        assert_eq!(SyncError.start_upload(), PendingSync);
        assert_eq!(Synced.start_upload(), Synced);
        assert_eq!(PendingSync.finish_upload(true), Synced);
        assert_eq!(PendingSync.finish_upload(false), SyncError);
        assert_eq!(Local.finish_upload(true), Local);
        assert_eq!(SyncError.finish_upload(true), SyncError);
        // The whole path of a local import.
        let status = Local.start_upload().finish_upload(false);
        assert_eq!(status, SyncError);
        assert_eq!(status.start_upload().finish_upload(true), Synced);
    }

    #[test]
    fn synced_records_need_an_account_to_change() {
        assert!(!can_modify(SyncStatus::Synced, false));
        assert!(can_modify(SyncStatus::Synced, true));
        for s in [
            SyncStatus::Local,
            SyncStatus::PendingSync,
            SyncStatus::SyncError,
        ] {
            assert!(can_modify(s, false));
        }
    }

    #[test]
    fn sync_offer_is_shown_once_a_day_at_most() {
        let day = SYNC_LATER_MS;
        assert!(!should_offer_sync(0, None, 1.0));
        assert!(should_offer_sync(2, None, 1.0));
        assert!(!should_offer_sync(2, Some(1_000.0), 1_000.0 + day - 1.0));
        assert!(should_offer_sync(2, Some(1_000.0), 1_000.0 + day));
        assert!(should_offer_sync(2, Some(5_000.0), 1_000.0));
    }

    #[test]
    fn timestamps_parse_with_offsets() {
        assert_eq!(parse_timestamp_ms("1970-01-01T00:00:00Z"), Some(0.0));
        assert_eq!(
            parse_timestamp_ms("1970-01-01T00:00:01.5+00:00"),
            Some(1_500.0)
        );
        assert_eq!(parse_timestamp_ms("1970-01-01T02:00:00+02:00"), Some(0.0));
        assert_eq!(parse_timestamp_ms("1969-12-31T19:00:00-05"), Some(0.0));
        assert_eq!(
            parse_timestamp_ms("2026-12-01 10:20:30.123456+00:00"),
            Some(1_796_120_430_123.456)
        );
        assert_eq!(parse_timestamp_ms("2026-13-01T00:00:00Z"), None);
        assert_eq!(parse_timestamp_ms("hier"), None);
    }

    fn track_row() -> Value {
        serde_json::json!({
            "id": "6f1c2a7e-9b1d-4a51-8f43-1d2e3c4b5a69",
            "owner": UID,
            "name": "Aneto",
            "source": "gpx",
            "original_filename": null,
            "geometry": {"type": "MultiLineString", "coordinates": [[[0.64, 42.69], [0.65, 42.63, 3000.0]]]},
            "color": "#F0509B",
            "visible": true,
            "distance_m": 8900.0, "ascent_m": 1500.0, "descent_m": 0.0,
            "min_ele_m": null, "max_ele_m": 3400.0,
            "elevation_source": "dem",
            "point_count": 2, "raw_point_count": 90, "segment_count": 1,
            "clipped": false, "outside_m": 0.0, "duration_s": null,
            "bbox_west": null, "bbox_south": null, "bbox_east": null, "bbox_north": null,
            "created_at": "2026-12-01T10:00:00+00:00",
            "updated_at": "2026-12-01T10:05:00.5+00:00"
        })
    }

    #[test]
    fn a_server_track_row_becomes_a_synced_record() {
        let t = StoredTrack::from_server_row(&track_row()).unwrap();
        assert_eq!(t.sync, SyncStatus::Synced);
        assert_eq!(t.name, "Aneto");
        assert_eq!(t.original_filename, "");
        assert_eq!(t.parts, vec![vec![[0.64, 42.69], [0.65, 42.63]]]);
        assert_eq!(t.bbox.west, 0.64);
        assert_eq!(t.bbox.north, 42.69);
        assert_eq!(t.updated_at_ms - t.created_at_ms, 300_500.0);
        assert_eq!(t.stats.min_ele_m, 0.0);
        assert_eq!(t.duration_s, None);
        // The row it would send back carries the same columns.
        let again = t.to_supabase_row();
        assert_eq!(again.id, t.id);
        let mut empty = track_row();
        empty["geometry"]["coordinates"] = serde_json::json!([]);
        assert!(StoredTrack::from_server_row(&empty).is_none());
    }

    #[test]
    fn a_server_photo_row_becomes_a_synced_record() {
        let row = serde_json::json!({
            "id": "9d1f0c1e-0c47-4a2f-9a8b-3f6f6f0a1b22",
            "owner": UID,
            "storage_path": format!("{UID}/9d1f0c1e-0c47-4a2f-9a8b-3f6f6f0a1b22.jpg"),
            "thumb_path": format!("{UID}/9d1f0c1e-0c47-4a2f-9a8b-3f6f6f0a1b22_thumb.jpg"),
            "file_name": "IMG_0042.jpg", "mime_type": "image/jpeg", "size_bytes": 2_400_000,
            "width": 4000, "height": 3000,
            "taken_at": "2026-07-14T08:12:09+00:00",
            "lon": 0.6402, "lat": 42.6551, "alt": 2410.0,
            "placement_source": "exif", "near_summit_osm_id": 4_002_741_u64,
            "source": "upload",
            "created_at": "2026-12-01T10:00:00+00:00",
            "updated_at": "2026-12-01T10:00:00+00:00"
        });
        let p = StoredPhoto::from_server_row(&row).unwrap();
        assert_eq!(p.owner.as_deref(), Some(UID));
        assert_eq!(p.sync, SyncStatus::Synced);
        assert_eq!(p.taken_at.as_deref(), Some("2026-07-14T08:12:09"));
        assert_eq!(p.taken_offset.as_deref(), Some("+00:00"));
        assert_eq!(p.placement_source, Some(PlacementSource::Exif));
        assert!(p.is_placed());
        // Files stay under the owner's folder when the row is rebuilt.
        let back = p.to_supabase_row(UID);
        assert!(path_in_owner_folder(UID, &back.storage_path));
        assert!(path_in_owner_folder(
            UID,
            back.thumb_path.as_deref().unwrap()
        ));
        assert_eq!(back.taken_at.as_deref(), Some("2026-07-14T08:12:09+00:00"));
    }
}
