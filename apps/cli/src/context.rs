//! What every command runs with: the options, the store and the output.

use std::time::Duration;

use mcp_core::{
    ElicitationPolicy, EventCategory, EventSink, ProtocolMode, RootsPolicy, SamplingPolicy,
    ServerRequestPolicy, ServerSpec, Session, SessionOptions, Snapshot,
};
use mcp_store::{NewCall, Store};
use serde_json::Value;

use crate::args::SourceArgs;
use crate::failure::Failure;
use crate::source::Source;
use crate::{saved, source, style};

pub(crate) struct Ctx {
    pub(crate) store: Option<Store>,
    pub(crate) timeout: Duration,
    pub(crate) events: bool,
    pub(crate) compact: bool,
}

impl Ctx {
    pub(crate) fn print(&self, value: &Value) -> Result<(), Failure> {
        let text = if self.compact {
            serde_json::to_string(value)
        } else {
            serde_json::to_string_pretty(value)
        }?;
        println!("{text}");
        Ok(())
    }

    pub(crate) async fn connect(
        &self,
        spec: ServerSpec,
        source: &SourceArgs,
    ) -> Result<Session, Failure> {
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
        // A terminal has no dialog to answer server requests. With `--events`
        // the sink has a listener, so the asking default would wait out its
        // timeout. Refuse, decline and advertise no roots instead.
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
        Ok(Session::connect(spec, options).await?)
    }

    /// Resolves a source to a snapshot.
    ///
    /// It reads a file, looks one up in the database, or connects and takes
    /// one. One taken is stored when `--db` is set and every list was read.
    pub(crate) async fn load_snapshot(
        &self,
        source: &SourceArgs,
        trailing: &[String],
    ) -> Result<Snapshot, Failure> {
        match source::parse(&source.source, trailing, &source.headers)? {
            Source::File(path) => source::load_snapshot(&path),
            Source::Saved { name, back } => {
                let store = self.store.as_ref().ok_or(Failure::SavedNeedsDatabase)?;
                let server = saved::find(store, &name)?;
                let summaries = store.list_snapshots(&server.id, back + 1)?;
                let summary = summaries.get(back).ok_or_else(|| Failure::NoSuchSnapshot {
                    name,
                    stored: summaries.len(),
                    back,
                })?;
                store
                    .get_snapshot(&summary.id)?
                    .map(|record| record.snapshot)
                    .ok_or_else(|| Failure::SnapshotGone(summary.id.clone()))
            }
            Source::Server(spec) => {
                let session = self.connect(spec.clone(), source).await?;
                let snapshot = session.snapshot().await?;
                // The other lists are still worth printing, but the store keeps
                // no snapshot with a list that failed. The app follows the same
                // rule, so a `saved:` baseline has every list.
                if let Some(id) = self.server_id(&spec, source)?
                    && let Some(store) = &self.store
                    && store.add_snapshot(&id, &snapshot)?.is_none()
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

    /// Returns the era to connect `spec` in.
    ///
    /// It is `--protocol` when given, else the mode the server is saved with in
    /// `--db`, else legacy.
    fn protocol(&self, spec: &ServerSpec, source: &SourceArgs) -> Result<ProtocolMode, Failure> {
        if let Some(mode) = &source.protocol {
            return ProtocolMode::parse(mode).ok_or_else(|| Failure::UnknownProtocol(mode.clone()));
        }
        let Some(store) = &self.store else {
            return Ok(ProtocolMode::default());
        };
        let saved = saved::existing_for(store, spec)?;
        Ok(saved.map(|server| server.protocol).unwrap_or_default())
    }

    /// Persists the server under a name derived from its spec, and returns its
    /// id.
    ///
    /// It is saved in the mode it was connected in.
    pub(crate) fn server_id(
        &self,
        spec: &ServerSpec,
        source: &SourceArgs,
    ) -> Result<Option<String>, Failure> {
        let Some(store) = &self.store else {
            return Ok(None);
        };
        let protocol = self.protocol(spec, source)?;
        Ok(Some(saved::server_for(store, spec, protocol)?.id))
    }

    pub(crate) fn record(&self, call: NewCall) -> Result<(), Failure> {
        if let Some(store) = &self.store {
            store.record_call(call)?;
        }
        Ok(())
    }
}
