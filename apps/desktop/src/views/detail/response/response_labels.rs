//! A response's labels: elapsed time, method and status.

use std::time::Duration;

use super::Shown;
use crate::calls::ResponseStatus;

/// Returns the clock of a request still waiting, in tenths of a second.
pub(super) fn running_label(elapsed: Duration) -> String {
    format!("{:.1} s", crate::clock::elapsed(elapsed).as_secs_f64())
}

/// Returns `0.4 ms` under ten milliseconds, whole milliseconds above.
pub(super) fn elapsed_label(elapsed: Duration) -> String {
    let ms = crate::clock::elapsed(elapsed).as_secs_f64() * 1000.0;
    if ms < 10.0 {
        format!("{ms:.1} ms")
    } else {
        format!("{:.0} ms", ms.round())
    }
}

/// Returns the header's facts: method and status.
pub(super) fn meta(shown: &Shown<'_>) -> String {
    let status = match &shown.status {
        ResponseStatus::Pending => "Pending",
        ResponseStatus::Ok => "OK",
        ResponseStatus::ToolError => "isError",
        ResponseStatus::Cancelled => "Cancelled",
        ResponseStatus::Failed(_) => "Failed",
    };
    format!("{} · {status}", shown.method)
}
