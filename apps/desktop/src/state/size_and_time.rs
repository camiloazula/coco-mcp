//! How the sizes and times of the model are written.

/// Human size of a JSON payload.
pub fn size_label(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// A History row's time, in local time: the time of day for a call made
/// today, with the date for an older one, so calls from different days never
/// read as out of order.
pub(crate) fn when_listed(at: time::OffsetDateTime, now: time::OffsetDateTime) -> String {
    let offset = crate::clock::offset();
    listed_label(
        crate::clock::at(at).to_offset(offset),
        crate::clock::at(now).to_offset(offset),
    )
}

/// [`when_listed`] for two times already in the same offset.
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

/// `HH:MM:SS.mmm` in the local zone.
pub(crate) fn time_label(at: time::OffsetDateTime) -> String {
    let local = crate::clock::at(at).to_offset(crate::clock::offset());
    let format = time::macros::format_description!("[hour]:[minute]:[second].[subsecond digits:3]");
    local.format(&format).unwrap_or_default()
}
