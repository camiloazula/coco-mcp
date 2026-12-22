//! Schema migrations, applied in order by `rusqlite_migration`.
//!
//! Never edit a shipped migration; append a new `M::up`.

use rusqlite_migration::{M, Migrations};

// V1's `collections` table was for named saved requests, which nothing ever
// offered: History replays a call and loads it back into the form. The table
// stays, empty, because a shipped migration is never edited.
const V1: &str = r"
CREATE TABLE servers (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    spec        TEXT NOT NULL,          -- ServerSpec JSON (keyring refs only)
    policy      TEXT NOT NULL,          -- ServerRequestPolicy JSON
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE snapshots (
    id          TEXT PRIMARY KEY,
    server_id   TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
    digest      TEXT NOT NULL,
    json        TEXT NOT NULL,          -- Snapshot JSON
    taken_at    TEXT NOT NULL
);
CREATE INDEX snapshots_server_taken ON snapshots(server_id, taken_at DESC);

CREATE TABLE calls (
    id          TEXT PRIMARY KEY,
    server_id   TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,          -- tool | resource | prompt
    name        TEXT NOT NULL,
    args        TEXT NOT NULL,          -- JSON
    result      TEXT,                   -- JSON, NULL when the call failed
    status      TEXT NOT NULL,          -- ok | tool_error | failed
    error       TEXT,                   -- message when status = failed
    elapsed_ms  INTEGER NOT NULL,
    at          TEXT NOT NULL
);
CREATE INDEX calls_server_at ON calls(server_id, at DESC);

CREATE TABLE collections (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    items       TEXT NOT NULL,          -- JSON array of CollectionItem
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE settings (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL           -- JSON
);
";

// The library default used to refuse every server request, and rows written
// by the command-line import or by `coco --db` carry its exact JSON. No
// screen can change a policy, so those rows move to the current default,
// which asks a person; any other policy is left as it is.
const V2: &str = r#"
UPDATE servers
SET policy = '{"sampling":{"mode":"prompt"},"elicitation":"prompt","roots":{"mode":"prompt"},"prompt_timeout":120}'
WHERE policy = '{"sampling":{"mode":"reject"},"elicitation":"decline","roots":{"mode":"fixed","roots":[]},"prompt_timeout":120}';
"#;

// When a server row was created or last changed was written on every insert
// and update, and read by nothing.
const V3: &str = r"
ALTER TABLE servers DROP COLUMN created_at;
ALTER TABLE servers DROP COLUMN updated_at;
";

// The protocol era a server is connected in (`ProtocolMode`). Every server
// saved before it connected with the handshake, which is `legacy`.
const V4: &str = r"
ALTER TABLE servers ADD COLUMN protocol TEXT NOT NULL DEFAULT 'legacy';
";

// Who made a call: the name an agent gave when it made one through the
// gateway. A call made in Coco or from the command line has none.
const V5: &str = r"
ALTER TABLE calls ADD COLUMN agent TEXT;
";

const MIGRATIONS_SLICE: &[M<'static>] = &[M::up(V1), M::up(V2), M::up(V3), M::up(V4), M::up(V5)];

/// All migrations, oldest first.
pub(crate) const MIGRATIONS: Migrations<'static> = Migrations::from_slice(MIGRATIONS_SLICE);

#[cfg(test)]
mod tests;
