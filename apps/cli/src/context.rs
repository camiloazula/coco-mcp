//! What every command runs with: the options, the store and the output.

use std::time::Duration;

use mcp_core::{
    ElicitationPolicy, EventCategory, EventSink, ProtocolMode, RootsPolicy, SamplingPolicy,
    ServerRequestPolicy, ServerSpec, Session, SessionOptions, Snapshot,
};
use mcp_store::{NewCall, Store};
use serde_json::Value;

use crate::args::SourceArgs;
use crate::source::Source;
use crate::{saved, source, style};

pub(crate) struct Ctx {
    pub(crate) store: Option<Store>,
    pub(crate) timeout: Duration,
    pub(crate) events: bool,
    pub(crate) compact: bool,
}

impl Ctx {
    pub(crate) fn print(&self, value: &Value) -> Result<(), String> {
        let text = if self.compact {
            serde_json::to_string(value)
        } else {
            serde_json::to_string_pretty(value)
        }
        .map_err(|error| error.to_string())?;
        println!("{text}");
        Ok(())
    }

    pub(crate) async fn connect(
        &self,
        spec: ServerSpec,
        source: &SourceArgs,
    ) -> Result<Session, String> {
        let transport = match &spec {
            ServerSpec::Http { url, .. } => source.transport(url).await?,
            ServerSpec::Stdio { .. } => mcp_core::transport::TransportOptions::default(),
        };
        let sink = EventSink::new(4096);
        if self.events {
            let mut events = sink.subscribe();
            tokio::spawn(async move {
                while let Ok(event) = events.recv().await {
                    let (tag, painted) = match event.kind.category() {
                        EventCategory::Stderr => ("stderr", style::WARN),
                        EventCategory::State => ("state", style::NOTE),
                        _ => ("wire", style::MUTED),
                    };
                    let summary = style::plain(event.kind.summary());
                    anstream::eprintln!("{painted}[{tag}]{painted:#} {summary}");
                }
            });
        }
        // A terminal has no dialog to answer server requests, and with
        // `--events` the sink has a listener, so the asking default would
        // wait out its timeout: refuse, decline and advertise no roots.
        let policy = ServerRequestPolicy {
            sampling: SamplingPolicy::Reject,
            elicitation: ElicitationPolicy::Decline,
            roots: RootsPolicy::Fixed { roots: Vec::new() },
            ..ServerRequestPolicy::default()
        };
        // The same answers inside a 2026-07-28 round trip: the session asks
        // this policy for them either way.
        let options = SessionOptions {
            policy,
            protocol: self.protocol(&spec, source)?,
            request_timeout: Some(self.timeout),
            client_name: "coco-mcp".into(),
            sink: Some(sink),
            transport,
            ..SessionOptions::default()
        };
        style::status("Connecting", spec.label());
        Session::connect(spec, options)
            .await
            .map_err(|error| error.to_string())
    }

    /// Resolve a source to a snapshot: read a file, look one up in the
    /// database, or connect and take one (storing it when `--db` is set and
    /// every list was read).
    pub(crate) async fn load_snapshot(
        &self,
        source: &SourceArgs,
        trailing: &[String],
    ) -> Result<Snapshot, String> {
        match source::parse(&source.source, trailing, &source.headers)? {
            Source::File(path) => source::load_snapshot(&path),
            Source::Saved { name, back } => {
                let store = self
                    .store
                    .as_ref()
                    .ok_or("`saved:` sources need --db <path>")?;
                let server = saved::find(store, &name)?;
                let summaries = store
                    .list_snapshots(&server.id, back + 1)
                    .map_err(|error| error.to_string())?;
                let summary = summaries.get(back).ok_or_else(|| {
                    format!(
                        "`{name}` has {} stored snapshot(s), none at offset ~{back}",
                        summaries.len()
                    )
                })?;
                store
                    .get_snapshot(&summary.id)
                    .map_err(|error| error.to_string())?
                    .map(|record| record.snapshot)
                    .ok_or_else(|| format!("snapshot {} vanished", summary.id))
            }
            Source::Server(spec) => {
                let session = self.connect(spec.clone(), source).await?;
                let snapshot = session
                    .snapshot()
                    .await
                    .map_err(|error| error.to_string())?;
                // The other lists are still worth printing, but the store
                // keeps no snapshot with a list that failed (the app follows
                // the same rule), so a `saved:` baseline has every list.
                if let Some(id) = self.server_id(&spec, source)?
                    && let Some(store) = &self.store
                    && store
                        .add_snapshot(&id, &snapshot)
                        .map_err(|error| error.to_string())?
                        .is_none()
                {
                    style::warn(
                        "snapshot not stored: a snapshot missing a list is never a baseline",
                    );
                }
                session.close();
                Ok(snapshot)
            }
        }
    }

    /// The era to connect `spec` in: `--protocol` when given, else the mode
    /// the server is saved with in `--db`, else legacy.
    fn protocol(&self, spec: &ServerSpec, source: &SourceArgs) -> Result<ProtocolMode, String> {
        if let Some(mode) = &source.protocol {
            return ProtocolMode::parse(mode)
                .ok_or_else(|| format!("--protocol: unknown mode `{mode}`"));
        }
        let Some(store) = &self.store else {
            return Ok(ProtocolMode::default());
        };
        let saved = saved::existing_for(store, spec).map_err(|error| error.to_string())?;
        Ok(saved.map(|server| server.protocol).unwrap_or_default())
    }

    /// Persist the server under a name derived from its spec, in the mode it
    /// was connected in, and return its id.
    pub(crate) fn server_id(
        &self,
        spec: &ServerSpec,
        source: &SourceArgs,
    ) -> Result<Option<String>, String> {
        let Some(store) = &self.store else {
            return Ok(None);
        };
        let protocol = self.protocol(spec, source)?;
        saved::server_for(store, spec, protocol)
            .map(|record| Some(record.id))
            .map_err(|error| error.to_string())
    }

    pub(crate) fn record(&self, call: NewCall) -> Result<(), String> {
        if let Some(store) = &self.store {
            store.record_call(call).map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}
