//! What the tools and prompts take and return, as their schemas state it.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Arguments for `echo`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct EchoArgs {
    /// Text to echo back.
    pub text: String,
}

/// Arguments for `add` (schema `v1`).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddArgs {
    /// Left operand.
    #[serde(rename = "a")]
    pub left: f64,
    /// Right operand.
    #[serde(rename = "b")]
    pub right: f64,
}

/// Arguments for `add` (schema `v2`): `precision` is new and required.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddArgsV2 {
    /// Left operand.
    #[serde(rename = "a")]
    pub left: f64,
    /// Right operand.
    #[serde(rename = "b")]
    pub right: f64,
    /// Decimal places to round the sum to.
    pub precision: u32,
}

/// Structured result of `add` and `multiply`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ArithmeticResult {
    /// The computed value.
    pub value: f64,
}

/// Arguments for `fail`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct FailArgs {
    /// Error text to return.
    pub message: String,
}

/// Arguments for `sleep`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SleepArgs {
    /// Milliseconds to wait before answering.
    pub millis: u64,
}

/// A user's role.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum UserRole {
    /// Full access.
    Admin,
    /// Regular access.
    Member,
    /// Read-only.
    Guest,
}

/// A postal address.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Address {
    /// Street and number.
    pub street: String,
    /// City.
    pub city: String,
}

/// A user record.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct User {
    /// Display name.
    pub name: String,
    /// Age in years.
    pub age: Option<u32>,
    /// Role.
    pub role: UserRole,
}

/// Arguments for `complex`: nested objects, arrays, enums, optionals and free JSON.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ComplexArgs {
    /// The user.
    pub user: User,
    /// Free-form tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Optional address.
    pub address: Option<Address>,
    /// Arbitrary JSON.
    pub metadata: Option<serde_json::Value>,
}

/// A string or a number, whichever the caller sends.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum StringOrNumber {
    /// A string.
    Text(String),
    /// A number.
    Number(i64),
}

/// A shape, told apart by its `kind`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Shape {
    /// A circle.
    Circle {
        /// Its radius.
        radius: f64,
    },
    /// A rectangle.
    Rect {
        /// Its width.
        width: f64,
        /// Its height.
        height: f64,
    },
}

/// Arguments for `kinds`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[schemars(
    description = "Arguments for `kinds`: one field of every type the form draws, and the\n\
      mixed cases a schema can state."
)]
pub struct KindsArgs {
    /// A string.
    pub text: String,
    /// An integer or null, and required: the caller says which.
    // `Option` alone is optional, and `required` alone drops the null.
    #[schemars(required, extend("type" = ["integer", "null"]))]
    pub score: Option<i32>,
    /// A string or null, and null unless set.
    #[serde(default)]
    pub nickname: Option<String>,
    /// A string or an integer.
    pub id: StringOrNumber,
    /// One of several object shapes, told apart by a tag.
    pub shape: Shape,
    /// A short lowercase word: a length, a pattern and a default.
    #[serde(default = "default_word")]
    #[schemars(length(min = 2, max = 8), regex(pattern = r"^[a-z]+$"))]
    pub word: String,
    /// An email address: a format.
    #[schemars(email)]
    pub email: String,
    /// A URL: another format.
    #[schemars(url)]
    pub link: String,
    /// An integer within bounds.
    #[schemars(range(min = 1, max = 10))]
    pub count: u8,
    /// A number.
    pub ratio: f64,
    /// A boolean.
    pub flag: bool,
    /// A choice among constants.
    pub role: UserRole,
    /// A list of strings.
    pub tags: Vec<String>,
    /// A list of objects.
    pub people: Vec<User>,
    /// A map from names to numbers.
    pub scores: HashMap<String, i32>,
    /// A pair: a fixed-length array of mixed types, with a default.
    #[serde(default = "default_pair")]
    pub pair: (String, i32),
    /// A nested object.
    pub address: Address,
    /// Anything: free JSON.
    pub extra: serde_json::Value,
}

/// Returns the `word` of [`KindsArgs`] when not given.
fn default_word() -> String {
    "hello".into()
}

/// Returns the `pair` of [`KindsArgs`] when not given.
fn default_pair() -> (String, i32) {
    ("a".into(), 1)
}

/// Arguments for `log`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LogArgs {
    /// One of `debug`, `info`, `warning`, `error`.
    pub level: String,
    /// Message text.
    pub message: String,
    /// How many times to send it, one notification each.
    #[serde(default)]
    #[schemars(
        description = "How many times to send it, one notification each (default 1, at most\n\
          [`MAX_LOG_BURST`]), so a client can be tested against a chatty server."
    )]
    pub count: Option<u32>,
}

/// Most notifications one `log` call sends.
pub const MAX_LOG_BURST: u32 = 1_000;

/// Arguments for `rows`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RowsArgs {
    /// How many rows to return (at most [`MAX_ROWS`]).
    pub count: u32,
}

/// Most rows one `rows` call returns.
pub const MAX_ROWS: u32 = 100_000;

/// Arguments for `text` and `markdown`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProseArgs {
    /// About how many kilobytes to return (default 256, at most
    /// [`MAX_PROSE_KB`]).
    #[serde(default)]
    pub kilobytes: Option<u32>,
}

/// Most kilobytes one `text` or `markdown` call returns.
pub const MAX_PROSE_KB: u32 = 8 * 1024;

/// Kilobytes `text` and `markdown` return when not told how many.
pub const DEFAULT_PROSE_KB: u32 = 256;

/// Arguments for the `long` prompt.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LongArgs {
    /// What the one message holds: `json`, `text` or `markdown`.
    pub kind: String,
    /// About how many kilobytes (default 256, at most [`MAX_PROSE_KB`]).
    #[serde(default)]
    pub kilobytes: Option<String>,
}

/// Arguments for `progress`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProgressArgs {
    /// How many steps to report (at most [`MAX_PROGRESS_STEPS`]).
    pub steps: u32,
    /// Milliseconds to wait before each step (default 50, at most ten seconds).
    #[serde(default)]
    pub delay_ms: Option<u64>,
}

/// Most steps one `progress` call reports.
pub const MAX_PROGRESS_STEPS: u32 = 1_000;

/// Arguments for `add_resource`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AddResourceArgs {
    /// Name of the resource, listed as `mock://extra/{name}`.
    pub name: String,
}

/// Arguments for `elicit`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ElicitArgs {
    /// Question to ask the user.
    pub question: String,
    /// Milliseconds to wait for the answer before withdrawing the request.
    #[serde(default)]
    #[schemars(
        description = "Milliseconds to wait for the answer before withdrawing the request\n\
          with `notifications/cancelled`; waits as long as it takes when absent."
    )]
    pub timeout_ms: Option<u64>,
    /// Ask the client to open this URL instead of filling a form.
    #[serde(default)]
    pub url: Option<String>,
    /// How many times a 2026-07-28 request is asked before it is answered.
    #[serde(default)]
    #[schemars(
        description = "On a 2026-07-28 request, ask this many times before answering,\n\
          counting in `requestState`, so a client's round limit can be tested."
    )]
    pub repeat: Option<u32>,
}

/// Arguments for `stderr`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StderrArgs {
    /// Lines to write.
    pub lines: Vec<String>,
}

/// Arguments for `exit`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExitArgs {
    /// Exit status of the process.
    pub code: i32,
    /// Milliseconds between the answer and the exit (default 50).
    #[serde(default)]
    pub delay_ms: Option<u64>,
}

/// Arguments for `sample`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SampleArgs {
    /// Prompt sent to the client's model.
    pub prompt: String,
}

/// Arguments for `multiply` (schema `v2` only).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MultiplyArgs {
    /// Left factor.
    #[serde(rename = "a")]
    pub left: f64,
    /// Right factor.
    #[serde(rename = "b")]
    pub right: f64,
}

/// Arguments for the `greet` prompt.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GreetArgs {
    /// Who to greet.
    pub name: String,
}

/// Arguments for the `summarize` prompt.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SummarizeArgs {
    /// Text to summarize.
    pub text: String,
    /// Optional style hint (`brief`, `detailed`).
    pub style: Option<String>,
}
