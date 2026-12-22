//! An observer that writes down what the gateway tells it.

use std::sync::Mutex;

use mcp_gateway::{ClientInfo, Direction, Observer, Traffic};

#[derive(Default)]
pub(crate) struct Recorder(Mutex<Vec<String>>, Mutex<Vec<(String, String)>>);

impl Recorder {
    pub(crate) fn log(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    /// Returns what was said about one server, in order.
    pub(crate) fn of(&self, namespace: &str) -> Vec<String> {
        self.1
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, _)| n == namespace)
            .map(|(_, line)| line.clone())
            .collect()
    }

    fn push(&self, what: String) {
        self.0.lock().unwrap().push(what);
    }

    fn push_for(&self, namespace: &str, what: String) {
        self.1
            .lock()
            .unwrap()
            .push((namespace.to_owned(), what.clone()));
        self.push(what);
    }
}

impl Observer for Recorder {
    fn opened(&self, namespace: &str, _: &str) {
        self.push_for(namespace, format!("opened {namespace}"));
    }

    fn client(&self, namespace: &str, _: &str, info: ClientInfo) {
        self.push_for(
            namespace,
            format!("client {} {}", info.name, info.version.unwrap_or_default()),
        );
    }

    fn frame(&self, namespace: &str, _: &str, traffic: Traffic<'_>) {
        let (direction, frame) = (traffic.direction, traffic.frame);
        let arrow = if direction == Direction::Outbound {
            "->"
        } else {
            "<-"
        };
        let what = frame["method"]
            .as_str()
            .map_or_else(|| format!("result {}", frame["id"]), str::to_owned);
        self.push_for(namespace, format!("{arrow} {what}"));
    }

    fn stderr(&self, namespace: &str, _: &str, line: &str) {
        self.push_for(namespace, format!("stderr {line}"));
    }

    fn closed(&self, namespace: &str, _: &str, reason: &str) {
        self.push_for(namespace, format!("closed {reason}"));
    }
}
