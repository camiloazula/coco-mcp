//! The request: GitHub's latest release, sent with the last answer's
//! `ETag`.
//!
//! GitHub allows 60 unauthenticated requests an hour per address, and a 304
//! does not count against them; once a day per install never comes near.
//! A check that fails is recorded as made, so an install that cannot reach
//! GitHub asks again the next day rather than on every run.

use std::path::Path;

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, ETAG, HeaderValue, IF_NONE_MATCH};
use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::{Release, State};

/// Why a check found nothing.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The request failed or timed out.
    #[error("cannot reach {0}")]
    Request(#[from] reqwest::Error),
    /// GitHub answered something other than 200 or 304.
    #[error("GitHub answered {0}")]
    Status(StatusCode),
    /// The answer was not a release this can read.
    #[error("unexpected answer: {0}")]
    Answer(String),
    /// The state could not be written.
    #[error("cannot write the update state: {0}")]
    Write(#[from] std::io::Error),
}

/// Returns the client every check uses.
///
/// It has rustls, [`crate::TIMEOUT`], and a `User-Agent` naming `version`,
/// which GitHub requires.
pub fn client(version: &str) -> Result<reqwest::Client, Error> {
    Ok(reqwest::Client::builder()
        .timeout(crate::TIMEOUT)
        .connect_timeout(crate::TIMEOUT)
        .user_agent(format!("coco-mcp/{version}"))
        .build()?)
}

/// The fields read from the answer.
#[derive(Debug, Deserialize)]
struct Answer {
    tag_name: String,
    html_url: String,
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Asks `url` for the latest release and records the answer in the state at
/// `path`.
///
/// Returns the state written, which also holds the user's choices.
pub async fn check(client: &reqwest::Client, url: &str, path: &Path) -> Result<State, Error> {
    // An answer that named no stable release is not worth keeping: a 304
    // to it would leave nothing to show.
    let known = State::load(path);
    let etag = known.etag.filter(|_| known.latest.is_some());
    let answer = ask(client, url, etag.as_deref()).await;
    let now = crate::now();
    let state = State::update(path, |state| {
        state.checked_at = Some(now);
        if let Ok(Some((release, etag))) = &answer {
            state.latest.clone_from(release);
            state.etag.clone_from(etag);
        }
    })?;
    answer.map(|_| state)
}

/// Returns the release GitHub names and the answer's `ETag`.
///
/// The whole is `None` when nothing changed since `etag`. The release is `None`
/// when the one named is not stable.
async fn ask(
    client: &reqwest::Client,
    url: &str,
    etag: Option<&str>,
) -> Result<Option<(Option<Release>, Option<String>)>, Error> {
    let mut request = client
        .get(url)
        .header(ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(etag) = etag.and_then(|etag| HeaderValue::from_str(etag).ok()) {
        request = request.header(IF_NONE_MATCH, etag);
    }
    let response = request.send().await?;
    match response.status() {
        StatusCode::NOT_MODIFIED => return Ok(None),
        StatusCode::OK => {}
        status => return Err(Error::Status(status)),
    }
    let etag = response
        .headers()
        .get(ETAG)
        .and_then(|etag| etag.to_str().ok())
        .map(str::to_owned);
    let answer: Answer = response.json().await?;
    Ok(Some((release(answer)?, etag)))
}

/// Returns the release an answer names, `None` for a draft or a prerelease.
fn release(answer: Answer) -> Result<Option<Release>, Error> {
    if answer.draft || answer.prerelease {
        return Ok(None);
    }
    let version = answer.tag_name.trim_start_matches('v');
    semver::Version::parse(version)
        .map_err(|error| Error::Answer(format!("tag {}: {error}", answer.tag_name)))?;
    let published_at = match &answer.published_at {
        Some(at) => OffsetDateTime::parse(at, &Rfc3339)
            .map_err(|error| Error::Answer(format!("published_at {at}: {error}")))?
            .unix_timestamp(),
        None => return Err(Error::Answer("no published_at".into())),
    };
    Ok(Some(Release {
        version: version.to_owned(),
        published_at,
        url: answer.html_url,
    }))
}

#[cfg(test)]
mod tests;
