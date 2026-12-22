//! How the sizes and times of the model are written.

/// Returns the human size of a JSON payload.
pub fn size_label(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Returns a History row's time, in local time.
///
/// A call made today shows the time of day, an older one the date too. Calls
/// from different days then never read as out of order.
pub(crate) fn when_listed(at: time::OffsetDateTime, now: time::OffsetDateTime) -> String {
    let offset = crate::clock::offset();
    listed_label(
        crate::clock::at(at).to_offset(offset),
        crate::clock::at(now).to_offset(offset),
    )
}

/// Returns the time [`when_listed`] does, for two times already in one offset.
pub(super) fn listed_label(at: time::OffsetDateTime, now: time::OffsetDateTime) -> String {
    let formatted = if at.date() == now.date() {
        at.format(time::macros::format_description!(
            "[hour]:[minute]:[second].[subsecond digits:3]"
        ))
    } else if at.year() == now.year() {
        at.format(time::macros::format_description!(
            "[month repr:short] [day padding:none] [hour]:[minute]"
        ))
    } else {
        at.format(time::macros::format_description!(
            "[year]-[month]-[day] [hour]:[minute]"
        ))
    };
    formatted.unwrap_or_default()
}

/// Returns `HH:MM:SS.mmm` in the local zone.
pub(crate) fn time_label(at: time::OffsetDateTime) -> String {
    let local = crate::clock::at(at).to_offset(crate::clock::offset());
    let format = time::macros::format_description!("[hour]:[minute]:[second].[subsecond digits:3]");
    local.format(&format).unwrap_or_default()
}
