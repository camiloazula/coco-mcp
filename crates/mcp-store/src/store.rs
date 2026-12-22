//! The [`Store`] handle and its queries.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use mcp_core::{ProtocolMode, ServerRequestPolicy, ServerSpec, Snapshot};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::migrations::MIGRATIONS;
use crate::records::{
    CallKind, CallRecord, CallStatus, NewCall, ServerRecord, SnapshotRecord, SnapshotSummary,
};
use crate::{Error, Result};

/// Makes `path` readable and writable by its owner alone.
///
/// Best effort: a filesystem that has no modes, or refuses, leaves the default.
#[cfg(unix)]
fn owner_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

/// Does nothing: Windows has no mode bits.
///
/// The profile directory is the user's own.
#[cfg(not(unix))]
fn owner_only(_path: &Path) {}

/// Cheap-to-clone handle to one SQLite database.
#[derive(Debug, Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

fn now() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into())
}

fn parse_time(text: &str) -> Result<OffsetDateTime> {
    OffsetDateTime::parse(text, &Rfc3339).map_err(|_| Error::Timestamp(text.to_owned()))
}

fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// A server to save with [`Store::add_servers`].
#[derive(Debug, Clone, Copy)]
pub struct NewServer<'a> {
    /// Unique display name.
    pub name: &'a str,
    /// How to connect.
    pub spec: &'a ServerSpec,
    /// How the app answers the server's requests.
    pub policy: &'a ServerRequestPolicy,
    /// The protocol era it is connected in.
    pub protocol: ProtocolMode,
}

impl Store {
    /// Opens (creating if needed) the database at `path` and migrates it.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        // Call arguments and results are the user's alone. Done before the
        // first write: SQLite gives the WAL and shared-memory files the
        // database file's mode when it creates them.
        owner_only(path);
        Self::init(conn)
    }

    /// Returns a private in-memory database (tests, `coco` without `--db`).
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    /// Returns `coco.db` in the platform's data directory for
    /// `coco-mcp`.
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "coco-mcp")
            .map(|dirs| dirs.data_dir().join("coco.db"))
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        MIGRATIONS.to_latest(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| Error::Poisoned)
    }

    // ------------------------------------------------------------------ servers

    /// Rejects specs that would persist a secret in plain text.
    fn check_spec(spec: &ServerSpec) -> Result<()> {
        if let ServerSpec::Http { headers, .. } = spec {
            for key in headers.keys() {
                let lower = key.to_ascii_lowercase();
                if lower == "authorization" || lower == "proxy-authorization" {
                    return Err(Error::SecretInSpec(format!(
                        "header `{key}` must be configured through auth, not stored as a header"
                    )));
                }
            }
        }
        if let ServerSpec::Stdio { env, .. } = spec {
            for key in env.keys() {
                let upper = key.to_ascii_uppercase();
                if upper.ends_with("_TOKEN")
                    || upper.ends_with("_SECRET")
                    || upper.ends_with("_API_KEY")
                    || upper == "API_KEY"
                {
                    return Err(Error::SecretInSpec(format!(
                        "environment variable `{key}` looks like a secret; pass it through the keyring"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Saves a new server, connected with the handshake
    /// ([`ProtocolMode::Legacy`]). `name` must be unique.
    pub fn add_server(
        &self,
        name: &str,
        spec: &ServerSpec,
        policy: &ServerRequestPolicy,
    ) -> Result<ServerRecord> {
        self.add_server_with(name, spec, policy, ProtocolMode::Legacy)
    }

    /// Saves a server as [`Self::add_server`] does, connected in `protocol`.
    pub fn add_server_with(
        &self,
        name: &str,
        spec: &ServerSpec,
        policy: &ServerRequestPolicy,
        protocol: ProtocolMode,
    ) -> Result<ServerRecord> {
        Self::check_spec(spec)?;
        let id = new_id();
        self.conn()?.execute(
            "INSERT INTO servers (id, name, spec, policy, protocol) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                id,
                name,
                serde_json::to_string(spec)?,
                serde_json::to_string(policy)?,
                protocol.as_str()
            ],
        )?;
        self.get_server(&id)?
            .ok_or_else(|| Error::NotFound(format!("server {id}")))
    }

    /// Saves several servers in one transaction.
    ///
    /// All of them are saved or, when one is refused or fails, none. Names must
    /// be unique, among themselves as well as against the servers already
    /// saved.
    pub fn add_servers(&self, servers: &[NewServer<'_>]) -> Result<Vec<ServerRecord>> {
        for server in servers {
            Self::check_spec(server.spec)?;
        }
        let ids: Vec<String> = servers.iter().map(|_| new_id()).collect();
        {
            let mut conn = self.conn()?;
            let tx = conn.transaction()?;
            for (server, id) in servers.iter().zip(&ids) {
                tx.execute(
                    "INSERT INTO servers (id, name, spec, policy, protocol) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        id,
                        server.name,
                        serde_json::to_string(server.spec)?,
                        serde_json::to_string(server.policy)?,
                        server.protocol.as_str()
                    ],
                )?;
            }
            tx.commit()?;
        }
        ids.iter()
            .map(|id| {
                self.get_server(id)?
                    .ok_or_else(|| Error::NotFound(format!("server {id}")))
            })
            .collect()
    }

    /// Updates name, spec, policy and protocol of an existing server.
    pub fn update_server(&self, record: &ServerRecord) -> Result<()> {
        Self::check_spec(&record.spec)?;
        let changed = self.conn()?.execute(
            "UPDATE servers SET name = ?2, spec = ?3, policy = ?4, protocol = ?5 WHERE id = ?1",
            params![
                record.id,
                record.name,
                serde_json::to_string(&record.spec)?,
                serde_json::to_string(&record.policy)?,
                record.protocol.as_str()
            ],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(format!("server {}", record.id)));
        }
        Ok(())
    }

    /// Fetches a server by id.
    pub fn get_server(&self, id: &str) -> Result<Option<ServerRecord>> {
        self.conn()?
            .query_row(
                "SELECT id, name, spec, policy, protocol FROM servers WHERE id = ?1",
                params![id],
                row_to_server,
            )
            .optional()?
            .transpose()
    }

    /// Fetches a server by its unique name.
    pub fn find_server_by_name(&self, name: &str) -> Result<Option<ServerRecord>> {
        self.conn()?
            .query_row(
                "SELECT id, name, spec, policy, protocol FROM servers WHERE name = ?1",
                params![name],
                row_to_server,
            )
            .optional()?
            .transpose()
    }

    /// Fetches the server named `name`, creating it when missing.
    pub fn get_or_add_server(&self, name: &str, spec: &ServerSpec) -> Result<ServerRecord> {
        match self.find_server_by_name(name)? {
            Some(existing) => Ok(existing),
            None => self.add_server(name, spec, &ServerRequestPolicy::default()),
        }
    }

    /// Returns all servers, by name.
    pub fn list_servers(&self) -> Result<Vec<ServerRecord>> {
        let conn = self.conn()?;
        let mut stmt =
            conn.prepare("SELECT id, name, spec, policy, protocol FROM servers ORDER BY name")?;
        let rows = stmt.query_map([], row_to_server)?;
        rows.map(|row| row?).collect()
    }

    /// Deletes a server and, by cascade, its snapshots and calls.
    pub fn delete_server(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn()?
            .execute("DELETE FROM servers WHERE id = ?1", params![id])?
            > 0)
    }

    // ---------------------------------------------------------------- snapshots

    /// Stores a snapshot for `server_id`.
    ///
    /// A snapshot with a list that failed ([`Snapshot::list_failures`]) is not
    /// stored and gives `Ok(None)`. It would become the baseline later
    /// snapshots and `saved:` diffs are measured against, with that list
    /// unread. The rule lives here so the app and `coco --db` cannot keep
    /// different baselines in one database.
    pub fn add_snapshot(
        &self,
        server_id: &str,
        snapshot: &Snapshot,
    ) -> Result<Option<SnapshotRecord>> {
        if !snapshot.list_failures.is_empty() {
            return Ok(None);
        }
        let id = new_id();
        let digest = snapshot.digest();
        let taken_at = snapshot
            .taken_at
            .format(&Rfc3339)
            .map_err(|_| Error::Timestamp("taken_at".into()))?;
        self.conn()?.execute(
            "INSERT INTO snapshots (id, server_id, digest, json, taken_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                id,
                server_id,
                digest,
                serde_json::to_string(snapshot)?,
                taken_at
            ],
        )?;
        Ok(Some(SnapshotRecord {
            id,
            server_id: server_id.to_owned(),
            digest,
            snapshot: snapshot.clone(),
        }))
    }

    /// Returns the most recent snapshot of `server_id`.
    pub fn latest_snapshot(&self, server_id: &str) -> Result<Option<SnapshotRecord>> {
        self.conn()?
            .query_row(
                "SELECT id, server_id, digest, json FROM snapshots WHERE server_id = ?1 ORDER BY taken_at DESC, id DESC LIMIT 1",
                params![server_id],
                row_to_snapshot,
            )
            .optional()?
            .transpose()
    }

    /// Fetches a snapshot by id.
    pub fn get_snapshot(&self, id: &str) -> Result<Option<SnapshotRecord>> {
        self.conn()?
            .query_row(
                "SELECT id, server_id, digest, json FROM snapshots WHERE id = ?1",
                params![id],
                row_to_snapshot,
            )
            .optional()?
            .transpose()
    }

    /// Returns the snapshot summaries of `server_id`, newest first.
    pub fn list_snapshots(&self, server_id: &str, limit: usize) -> Result<Vec<SnapshotSummary>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, server_id, digest, taken_at FROM snapshots WHERE server_id = ?1 ORDER BY taken_at DESC, id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![server_id, row_limit(limit)], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        rows.map(|row| {
            let (id, server_id, digest, taken_at) = row?;
            Ok(SnapshotSummary {
                id,
                server_id,
                digest,
                taken_at: parse_time(&taken_at)?,
            })
        })
        .collect()
    }

    // -------------------------------------------------------------------- calls

    /// Appends a call to the history.
    pub fn record_call(&self, call: NewCall) -> Result<CallRecord> {
        let id = new_id();
        let at = now();
        self.conn()?.execute(
            "INSERT INTO calls (id, server_id, kind, name, args, result, status, error, elapsed_ms, at, agent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id,
                call.server_id,
                call.kind.as_str(),
                call.name,
                serde_json::to_string(&call.args)?,
                call.result
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
                call.status.as_str(),
                call.error,
                i64::try_from(call.elapsed_ms).unwrap_or(i64::MAX),
                at,
                call.agent
            ],
        )?;
        Ok(CallRecord {
            id,
            server_id: call.server_id,
            kind: call.kind,
            name: call.name,
            args: call.args,
            result: call.result,
            status: call.status,
            error: call.error,
            elapsed_ms: call.elapsed_ms,
            at: parse_time(&at)?,
            agent: call.agent,
        })
    }

    /// Returns calls, newest first, optionally restricted to one server.
    ///
    /// They are ordered by the time `at` names, not its text: RFC 3339 drops
    /// trailing zeros from the fraction, so `…05.1Z` would sort after
    /// `…05.12Z`. Calls within the same millisecond fall back to their
    /// time-ordered ids.
    pub fn list_calls(&self, server_id: Option<&str>, limit: usize) -> Result<Vec<CallRecord>> {
        let conn = self.conn()?;
        let sql = match server_id {
            Some(_) => {
                "SELECT id, server_id, kind, name, args, result, status, error, elapsed_ms, at, agent FROM calls WHERE server_id = ?1 ORDER BY julianday(at) DESC, id DESC LIMIT ?2"
            }
            None => {
                "SELECT id, server_id, kind, name, args, result, status, error, elapsed_ms, at, agent FROM calls WHERE ?1 IS NULL ORDER BY julianday(at) DESC, id DESC LIMIT ?2"
            }
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![server_id, row_limit(limit)], row_to_call)?;
        rows.map(|row| row?).collect()
    }

    /// Fetches one call.
    pub fn get_call(&self, id: &str) -> Result<Option<CallRecord>> {
        self.conn()?
            .query_row(
                "SELECT id, server_id, kind, name, args, result, status, error, elapsed_ms, at, agent FROM calls WHERE id = ?1",
                params![id],
                row_to_call,
            )
            .optional()?
            .transpose()
    }

    /// Keeps the newest `keep` calls agents made through the gateway to
    /// `server_id`.
    ///
    /// The older ones are deleted. A call made in Coco is never touched.
    /// Returns how many rows were removed.
    pub fn prune_agent_calls(&self, server_id: &str, keep: usize) -> Result<usize> {
        Ok(self.conn()?.execute(
            "DELETE FROM calls WHERE server_id = ?1 AND agent IS NOT NULL AND id NOT IN (
                 SELECT id FROM calls WHERE server_id = ?1 AND agent IS NOT NULL
                 ORDER BY julianday(at) DESC, id DESC LIMIT ?2)",
            params![server_id, row_limit(keep)],
        )?)
    }

    /// Deletes one recorded call.
    ///
    /// Returns whether a row was removed.
    pub fn delete_call(&self, id: &str) -> Result<bool> {
        let removed = self
            .conn()?
            .execute("DELETE FROM calls WHERE id = ?1", params![id])?;
        Ok(removed > 0)
    }

    /// Deletes history, optionally for one server.
    ///
    /// Returns rows removed.
    pub fn clear_calls(&self, server_id: Option<&str>) -> Result<usize> {
        let conn = self.conn()?;
        Ok(match server_id {
            Some(id) => conn.execute("DELETE FROM calls WHERE server_id = ?1", params![id])?,
            None => conn.execute("DELETE FROM calls", [])?,
        })
    }

    // ----------------------------------------------------------------- settings

    /// Reads a typed setting.
    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> = self
            .conn()?
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        raw.map(|text| serde_json::from_str(&text).map_err(Error::from))
            .transpose()
    }

    /// Writes a typed setting (upsert).
    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.conn()?.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    /// Removes a setting.
    ///
    /// Returns whether it existed.
    pub fn delete_setting(&self, key: &str) -> Result<bool> {
        Ok(self
            .conn()?
            .execute("DELETE FROM settings WHERE key = ?1", params![key])?
            > 0)
    }
}

type RowResult<T> = rusqlite::Result<Result<T>>;

/// Turns a count of rows into SQLite's integer, capped at the largest one.
fn row_limit(rows: usize) -> i64 {
    i64::try_from(rows).unwrap_or(i64::MAX)
}

fn row_to_server(row: &rusqlite::Row<'_>) -> RowResult<ServerRecord> {
    let id: String = row.get(0)?;
    let name: String = row.get(1)?;
    let spec: String = row.get(2)?;
    let policy: String = row.get(3)?;
    let protocol: String = row.get(4)?;
    Ok((|| {
        Ok(ServerRecord {
            id,
            name,
            spec: serde_json::from_str(&spec)?,
            policy: serde_json::from_str(&policy)?,
            protocol: ProtocolMode::parse(&protocol)
                .ok_or_else(|| Error::NotFound(format!("protocol `{protocol}`")))?,
        })
    })())
}

fn row_to_snapshot(row: &rusqlite::Row<'_>) -> RowResult<SnapshotRecord> {
    let id: String = row.get(0)?;
    let server_id: String = row.get(1)?;
    let digest: String = row.get(2)?;
    let json: String = row.get(3)?;
    Ok((|| {
        Ok(SnapshotRecord {
            id,
            server_id,
            digest,
            snapshot: serde_json::from_str(&json)?,
        })
    })())
}

fn row_to_call(row: &rusqlite::Row<'_>) -> RowResult<CallRecord> {
    let id: String = row.get(0)?;
    let server_id: String = row.get(1)?;
    let kind: String = row.get(2)?;
    let name: String = row.get(3)?;
    let args: String = row.get(4)?;
    let result: Option<String> = row.get(5)?;
    let status: String = row.get(6)?;
    let error: Option<String> = row.get(7)?;
    let elapsed_ms: i64 = row.get(8)?;
    let at: String = row.get(9)?;
    let agent: Option<String> = row.get(10)?;
    Ok((|| {
        Ok(CallRecord {
            id,
            server_id,
            kind: CallKind::parse(&kind)
                .ok_or_else(|| Error::NotFound(format!("call kind `{kind}`")))?,
            name,
            args: serde_json::from_str::<Value>(&args)?,
            result: result
                .map(|text| serde_json::from_str::<Value>(&text))
                .transpose()?,
            status: CallStatus::parse(&status)
                .ok_or_else(|| Error::NotFound(format!("call status `{status}`")))?,
            error,
            elapsed_ms: u64::try_from(elapsed_ms).unwrap_or(0),
            at: parse_time(&at)?,
            agent,
        })
    })())
}

#[cfg(test)]
mod tests;
