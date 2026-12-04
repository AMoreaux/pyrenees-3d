//! What a sync does, decided without any I/O (US-13).
//!
//! The viewer (`pyren3d-viewer/src/sync.rs`, wasm only) reads the records of
//! the browser (IndexedDB) and the rows of the account (Supabase), asks
//! [`plan_pull`] what to do, and carries the steps out. The same function
//! runs in the unit tests below against an in-memory fake of both stores, so
//! the logic that is tested is the logic that runs.
//!
//! Rules (see also [`crate::last_write_wins`]):
//! - a server row the browser does not have is added, `Synced`;
//! - a record on both sides keeps the copy with the larger `updated_at`:
//!   the server's replaces the browser's (`Synced`), the browser's is pushed;
//!   equal means the same version, marked `Synced`;
//! - a browser record missing from the server is pushed when it is waiting
//!   (`PendingSync`) or failed (`SyncError`): this is the retry on reconnect;
//!   it is removed when it was `Synced` (deleted on another computer); a
//!   `Local` import is kept and only counted for the « Synchroniser (N) »
//!   offer: it is never uploaded without the user asking.

use crate::account::{pull_decision, PullAction};
use crate::track_store::SyncStatus;

/// A browser record, as the plan sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalEntry {
    pub id: String,
    pub updated_at_ms: f64,
    pub sync: SyncStatus,
}

/// A server row, as the plan sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteEntry {
    pub id: String,
    pub updated_at_ms: f64,
}

/// One thing to do for one id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncStep {
    /// Write the server copy into the browser, `Synced` (new, or newer than
    /// the browser's).
    TakeServer { id: String },
    /// Same version on both sides: the browser copy becomes `Synced`.
    MarkSynced { id: String },
    /// Upload the browser copy. `on_server`: a row with this id exists (for
    /// a photo, its files are already in Storage and only the row is sent).
    Push { id: String, on_server: bool },
    /// A synced copy deleted on the server leaves the browser.
    DeleteLocal { id: String },
    /// Nothing to do (already in step, or a local import waiting for the
    /// offer).
    Keep { id: String },
}

impl SyncStep {
    pub fn id(&self) -> &str {
        match self {
            SyncStep::TakeServer { id }
            | SyncStep::MarkSynced { id }
            | SyncStep::Push { id, .. }
            | SyncStep::DeleteLocal { id }
            | SyncStep::Keep { id } => id,
        }
    }
}

/// The steps of one pull, server rows first (in their order), then the
/// browser records the server does not have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncPlan {
    pub steps: Vec<SyncStep>,
    /// Local imports left untouched: the count of the « Synchroniser (N) »
    /// offer.
    pub offer: usize,
}

impl SyncPlan {
    /// Ids to upload, with `on_server`.
    pub fn pushes(&self) -> impl Iterator<Item = (&str, bool)> {
        self.steps.iter().filter_map(|step| match step {
            SyncStep::Push { id, on_server } => Some((id.as_str(), *on_server)),
            _ => None,
        })
    }
}

/// Decides a pull: see the module documentation.
pub fn plan_pull(local: &[LocalEntry], server: &[RemoteEntry]) -> SyncPlan {
    let mut plan = SyncPlan::default();
    for row in server {
        let mine = local.iter().find(|m| m.id == row.id);
        let id = row.id.clone();
        let step = match pull_decision(mine.map(|m| m.updated_at_ms), row.updated_at_ms) {
            PullAction::AddServer | PullAction::TakeServer => SyncStep::TakeServer { id },
            PullAction::MarkSynced => match mine {
                Some(m) if m.sync != SyncStatus::Synced => SyncStep::MarkSynced { id },
                _ => SyncStep::Keep { id },
            },
            PullAction::KeepLocalAndPush => SyncStep::Push {
                id,
                on_server: true,
            },
        };
        plan.steps.push(step);
    }
    for m in local {
        if server.iter().any(|row| row.id == m.id) {
            continue;
        }
        let id = m.id.clone();
        let step = match m.sync {
            SyncStatus::PendingSync | SyncStatus::SyncError => SyncStep::Push {
                id,
                on_server: false,
            },
            SyncStatus::Synced => SyncStep::DeleteLocal { id },
            SyncStatus::Local => {
                plan.offer += 1;
                SyncStep::Keep { id }
            }
        };
        plan.steps.push(step);
    }
    plan
}

/// Ids the « Synchroniser (N) » button (every local import and every failed
/// upload) or « Réessayer » in the panel (`only_failed`: the failed ones)
/// uploads.
pub fn plan_upload(local: &[LocalEntry], only_failed: bool) -> Vec<String> {
    local
        .iter()
        .filter(|m| {
            m.sync == SyncStatus::SyncError || (!only_failed && m.sync == SyncStatus::Local)
        })
        .map(|m| m.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    //! An in-memory simulation: a fake browser store, a fake server with an
    //! "offline" switch and per-id failures, and the same steps the viewer
    //! carries out.

    use std::collections::{BTreeMap, BTreeSet};

    use super::*;
    use crate::account::plan_sign_out;
    use SyncStatus::*;

    #[derive(Clone, Debug, PartialEq)]
    struct Rec {
        updated_at_ms: f64,
        sync: SyncStatus,
        body: String,
    }

    #[derive(Default)]
    struct FakeLocal {
        records: BTreeMap<String, Rec>,
    }

    impl FakeLocal {
        fn add(&mut self, id: &str, updated_at_ms: f64, sync: SyncStatus, body: &str) {
            self.records.insert(
                id.into(),
                Rec {
                    updated_at_ms,
                    sync,
                    body: body.into(),
                },
            );
        }
        fn entries(&self) -> Vec<LocalEntry> {
            self.records
                .iter()
                .map(|(id, r)| LocalEntry {
                    id: id.clone(),
                    updated_at_ms: r.updated_at_ms,
                    sync: r.sync,
                })
                .collect()
        }
        fn sync_of(&self, id: &str) -> Option<SyncStatus> {
            self.records.get(id).map(|r| r.sync)
        }
        fn body_of(&self, id: &str) -> Option<&str> {
            self.records.get(id).map(|r| r.body.as_str())
        }
    }

    /// The server: rows with the `updated_at` its trigger stamps.
    #[derive(Default)]
    struct FakeRemote {
        rows: BTreeMap<String, (f64, String)>,
        clock_ms: f64,
        offline: bool,
        failing: BTreeSet<String>,
        upserts: Vec<String>,
    }

    #[derive(Debug)]
    struct Down;

    impl FakeRemote {
        fn select(&self) -> Result<Vec<RemoteEntry>, Down> {
            if self.offline {
                return Err(Down);
            }
            Ok(self
                .rows
                .iter()
                .map(|(id, (at, _))| RemoteEntry {
                    id: id.clone(),
                    updated_at_ms: *at,
                })
                .collect())
        }
        fn upsert(&mut self, id: &str, body: &str) -> Result<f64, Down> {
            if self.offline || self.failing.contains(id) {
                return Err(Down);
            }
            self.clock_ms += 1_000.0;
            self.rows
                .insert(id.to_string(), (self.clock_ms, body.to_string()));
            self.upserts.push(id.to_string());
            Ok(self.clock_ms)
        }
        fn add(&mut self, id: &str, at: f64, body: &str) {
            self.rows.insert(id.into(), (at, body.into()));
            self.clock_ms = self.clock_ms.max(at);
        }
    }

    /// One push, as `sync::push_track` does it.
    fn push(local: &mut FakeLocal, remote: &mut FakeRemote, id: &str) {
        let Some(rec) = local.records.get_mut(id) else {
            return;
        };
        rec.sync = rec.sync.start_upload();
        let body = rec.body.clone();
        let result = remote.upsert(id, &body);
        let rec = local.records.get_mut(id).unwrap();
        rec.sync = rec.sync.finish_upload(result.is_ok());
        if let Ok(at) = result {
            rec.updated_at_ms = at;
        }
    }

    /// Sign-in, reload or the browser's `online` event: pull, then push what
    /// the plan says. Returns the plan, or `None` when the server is down.
    fn reconnect(local: &mut FakeLocal, remote: &mut FakeRemote) -> Option<SyncPlan> {
        let server = remote.select().ok()?;
        let plan = plan_pull(&local.entries(), &server);
        for step in &plan.steps {
            match step {
                SyncStep::TakeServer { id } => {
                    let (at, body) = remote.rows[id].clone();
                    local.add(id, at, Synced, &body);
                }
                SyncStep::MarkSynced { id } => local.records.get_mut(id).unwrap().sync = Synced,
                SyncStep::Push { id, .. } => local.records.get_mut(id).unwrap().sync = PendingSync,
                SyncStep::DeleteLocal { id } => {
                    local.records.remove(id);
                }
                SyncStep::Keep { .. } => {}
            }
        }
        let ids: Vec<String> = plan.pushes().map(|(id, _)| id.to_string()).collect();
        for id in ids {
            push(local, remote, &id);
        }
        Some(plan)
    }

    /// « Synchroniser (N) ».
    fn accept_offer(local: &mut FakeLocal, remote: &mut FakeRemote) {
        for id in plan_upload(&local.entries(), false) {
            push(local, remote, &id);
        }
    }

    fn sign_out(local: &mut FakeLocal) {
        let entries = local.entries();
        let plan = plan_sign_out(entries.iter().map(|e| (e.id.as_str(), e.sync)));
        for id in plan.drop_ids {
            local.records.remove(&id);
        }
        for id in plan.keep_ids {
            local.records.get_mut(&id).unwrap().sync = Local;
        }
    }

    #[test]
    fn local_imports_wait_for_the_offer_and_are_counted() {
        let mut local = FakeLocal::default();
        let mut remote = FakeRemote::default();
        local.add("l1", 10.0, Local, "a");
        local.add("l2", 11.0, Local, "b");
        let plan = reconnect(&mut local, &mut remote).unwrap();
        assert_eq!(plan.offer, 2);
        assert!(remote.upserts.is_empty(), "nothing uploaded silently");
        assert_eq!(local.sync_of("l1"), Some(Local));
        assert_eq!(
            plan.steps,
            vec![
                SyncStep::Keep { id: "l1".into() },
                SyncStep::Keep { id: "l2".into() },
            ]
        );
        // The user accepts the offer.
        accept_offer(&mut local, &mut remote);
        assert_eq!(local.sync_of("l1"), Some(Synced));
        assert_eq!(local.sync_of("l2"), Some(Synced));
        assert_eq!(remote.rows.len(), 2);
        assert_eq!(reconnect(&mut local, &mut remote).unwrap().offer, 0);
    }

    #[test]
    fn pending_and_failed_records_are_pushed_on_reconnect() {
        let mut local = FakeLocal::default();
        let mut remote = FakeRemote::default();
        local.add("p", 10.0, PendingSync, "p");
        local.add("e", 11.0, SyncError, "e");
        local.add("l", 12.0, Local, "l");
        let plan = reconnect(&mut local, &mut remote).unwrap();
        let pushes: Vec<(&str, bool)> = plan.pushes().collect();
        assert_eq!(pushes, vec![("e", false), ("p", false)]);
        assert_eq!(local.sync_of("p"), Some(Synced));
        assert_eq!(local.sync_of("e"), Some(Synced));
        assert_eq!(local.sync_of("l"), Some(Local));
        assert_eq!(remote.upserts, vec!["e".to_string(), "p".to_string()]);
        // The browser copy took the server's stamp: both compare equal now.
        assert_eq!(local.records["p"].updated_at_ms, remote.rows["p"].0);
        let again = reconnect(&mut local, &mut remote).unwrap();
        assert_eq!(again.pushes().count(), 0);
    }

    #[test]
    fn remote_only_records_are_pulled_as_synced() {
        let mut local = FakeLocal::default();
        let mut remote = FakeRemote::default();
        remote.add("r", 500.0, "from the other computer");
        let plan = reconnect(&mut local, &mut remote).unwrap();
        assert_eq!(plan.steps, vec![SyncStep::TakeServer { id: "r".into() }]);
        assert_eq!(local.sync_of("r"), Some(Synced));
        assert_eq!(local.body_of("r"), Some("from the other computer"));
        assert_eq!(local.records["r"].updated_at_ms, 500.0);
        assert!(remote.upserts.is_empty());
    }

    #[test]
    fn last_write_wins_both_ways() {
        let mut local = FakeLocal::default();
        let mut remote = FakeRemote::default();
        // Server newer: replaces the browser copy, even a pending one.
        remote.add("s", 2_000.0, "server");
        local.add("s", 1_000.0, PendingSync, "browser");
        // Browser newer (edited offline): uploaded.
        remote.add("b", 1_000.0, "server");
        local.add("b", 2_000.0, PendingSync, "browser");
        // Same version: just marked synced.
        remote.add("same", 1_500.0, "x");
        local.add("same", 1_500.2, SyncError, "x");
        let plan = reconnect(&mut local, &mut remote).unwrap();
        assert!(plan
            .steps
            .contains(&SyncStep::TakeServer { id: "s".into() }));
        assert!(plan.steps.contains(&SyncStep::Push {
            id: "b".into(),
            on_server: true
        }));
        assert!(plan
            .steps
            .contains(&SyncStep::MarkSynced { id: "same".into() }));
        assert_eq!(local.body_of("s"), Some("server"));
        assert_eq!(local.sync_of("s"), Some(Synced));
        assert_eq!(remote.rows["b"].1, "browser");
        assert_eq!(local.sync_of("b"), Some(Synced));
        assert_eq!(local.sync_of("same"), Some(Synced));
        assert_eq!(remote.upserts, vec!["b".to_string()]);
    }

    #[test]
    fn deleted_on_the_server_leaves_only_synced_copies() {
        let mut local = FakeLocal::default();
        let mut remote = FakeRemote::default();
        local.add("synced", 10.0, Synced, "gone elsewhere");
        local.add("local", 10.0, Local, "mine");
        local.add("pending", 10.0, PendingSync, "waiting");
        remote.failing.insert("pending".into());
        let plan = reconnect(&mut local, &mut remote).unwrap();
        assert!(plan.steps.contains(&SyncStep::DeleteLocal {
            id: "synced".into()
        }));
        assert_eq!(local.sync_of("synced"), None);
        assert_eq!(local.sync_of("local"), Some(Local));
        assert_eq!(local.sync_of("pending"), Some(SyncError));
    }

    #[test]
    fn a_failed_push_is_retried_on_the_next_reconnect() {
        let mut local = FakeLocal::default();
        let mut remote = FakeRemote::default();
        local.add("t", 10.0, PendingSync, "track");
        // Offline: nothing happens, nothing is lost.
        remote.offline = true;
        assert!(reconnect(&mut local, &mut remote).is_none());
        assert_eq!(local.sync_of("t"), Some(PendingSync));
        // Back online, but the upload is refused.
        remote.offline = false;
        remote.failing.insert("t".into());
        reconnect(&mut local, &mut remote).unwrap();
        assert_eq!(local.sync_of("t"), Some(SyncError));
        assert!(remote.rows.is_empty());
        // The next reconnect retries it by itself.
        remote.failing.clear();
        let plan = reconnect(&mut local, &mut remote).unwrap();
        assert_eq!(plan.pushes().collect::<Vec<_>>(), vec![("t", false)]);
        assert_eq!(local.sync_of("t"), Some(Synced));
        assert_eq!(remote.rows["t"].1, "track");
    }

    #[test]
    fn sign_out_drops_synced_copies_and_keeps_the_rest_local() {
        let mut local = FakeLocal::default();
        local.add("s", 1.0, Synced, "");
        local.add("l", 1.0, Local, "");
        local.add("p", 1.0, PendingSync, "");
        local.add("e", 1.0, SyncError, "");
        sign_out(&mut local);
        assert_eq!(local.sync_of("s"), None);
        for id in ["l", "p", "e"] {
            assert_eq!(local.sync_of(id), Some(Local), "{id}");
        }
        // Signed out, they are now local imports for the next offer.
        let plan = plan_pull(&local.entries(), &[]);
        assert_eq!(plan.offer, 3);
        assert_eq!(plan.pushes().count(), 0);
    }

    #[test]
    fn upload_lists() {
        let entries = vec![
            LocalEntry {
                id: "l".into(),
                updated_at_ms: 0.0,
                sync: Local,
            },
            LocalEntry {
                id: "e".into(),
                updated_at_ms: 0.0,
                sync: SyncError,
            },
            LocalEntry {
                id: "s".into(),
                updated_at_ms: 0.0,
                sync: Synced,
            },
        ];
        assert_eq!(plan_upload(&entries, false), vec!["l", "e"]);
        assert_eq!(plan_upload(&entries, true), vec!["e"]);
        assert_eq!(SyncStep::Keep { id: "x".into() }.id(), "x");
    }
}
