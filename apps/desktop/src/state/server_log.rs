//! The log of one server: its rows, their ids and its budget.

use super::log_row::LogRow;

/// Rows one server's log keeps; the oldest go first.
pub(super) const MAX_LOG_ROWS: usize = 5000;

/// Serialized payload bytes one server's log keeps, ~6.5 KB a row at the row
/// cap, so a session of large results cannot hold unbounded memory. It counts
/// compact JSON, not the parsed values, which take a few times as much, nor
/// the lowercased text the drawer's filter reads, about as much again.
pub const LOG_BYTE_BUDGET: usize = 32 * 1024 * 1024;

/// The log of one server.
#[derive(Debug, Default)]
pub struct ServerLog {
    /// The rows, oldest first. Private so that every row gets its id.
    pub(super) rows: Vec<LogRow>,
    /// Id the next row pushed gets.
    next_id: u64,
    /// Sum of the rows' [`LogRow::bytes`], kept under [`LOG_BYTE_BUDGET`].
    pub(super) bytes: usize,
    /// Whether a row of an agent's traffic through the gateway was logged.
    ///
    /// The drawer gives the rows a column for the agent then.
    has_agents: bool,
}

impl ServerLog {
    /// Log rows, oldest first.
    pub fn rows(&self) -> &[LogRow] {
        &self.rows
    }

    /// Id of the oldest row still logged, or of the next row when the log is
    /// empty: every row with a lower id has left the log. Ids are handed out
    /// in order and rows leave only from the front, so the row at index `index`
    /// has id `first_id() + index`.
    pub fn first_id(&self) -> u64 {
        self.rows.first().map_or(self.next_id, |row| row.row_id)
    }

    /// Id the next row pushed gets.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    /// Append a log row under the next id, dropping the oldest beyond the row
    /// cap or the byte budget; the row just added always stays. Returns how
    /// many rows were dropped.
    pub fn push(&mut self, mut row: LogRow) -> usize {
        self.has_agents |= row.agent.is_some();
        row.row_id = self.next_id;
        self.next_id += 1;
        self.bytes += row.bytes;
        self.rows.push(row);
        let mut excess = 0;
        for row in &self.rows {
            let left = self.rows.len() - excess;
            if left <= MAX_LOG_ROWS && (self.bytes <= LOG_BYTE_BUDGET || left == 1) {
                break;
            }
            self.bytes = self.bytes.saturating_sub(row.bytes);
            excess += 1;
        }
        self.rows.drain(..excess);
        excess
    }

    /// Empty the log. Ids carry on from where it ended.
    pub(super) fn clear(&mut self) {
        self.rows.clear();
        self.bytes = 0;
        self.has_agents = false;
    }

    /// Whether the log holds rows of an agent's traffic through the gateway.
    pub fn has_agents(&self) -> bool {
        self.has_agents
    }

    /// Mark where a new session's rows start. The previous session's rows
    /// stay: its stderr and its failure may be the only record of why it
    /// ended. A session that logged nothing adds no second separator.
    /// Returns how many rows the cap dropped.
    pub(super) fn start_session(&mut self, at: time::OffsetDateTime) -> usize {
        if self.rows.last().is_some_and(|row| !row.session_break) {
            self.push(LogRow::session_break(at))
        } else {
            0
        }
    }
}
