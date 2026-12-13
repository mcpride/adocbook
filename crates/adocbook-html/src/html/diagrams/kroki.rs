//! Diagrams rendered by a [Kroki](https://kroki.io/) server.
//!
//! The source of a diagram is sent to the server when the book is built, not
//! by the readers' browsers, so the book works offline and the readers don't
//! contact the server. The SVG is kept in a cache in the temporary directory,
//! so that a diagram is only sent again when it changes.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tracing::debug;

/// The SVG of the diagrams that were rendered while the program runs, like
/// when `serve` builds the book again.
static CACHE: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
});

/// Renders a diagram of the type `kind`, like `plantuml`, to SVG.
pub(super) fn render(server: &str, kind: &str, source: &str) -> Result<String, String> {
    let key = hex::encode(Sha256::digest(format!("{server}\n{kind}\n{source}")));
    if let Some(svg) = CACHE.lock().unwrap().get(&key) {
        return Ok(svg.clone());
    }
    let file = cache_dir().join(format!("{key}.svg"));
    if let Ok(svg) = std::fs::read_to_string(&file) {
        CACHE.lock().unwrap().insert(key, svg.clone());
        return Ok(svg);
    }

    let url = format!("{server}/{kind}/svg");
    debug!("Sending a {kind} diagram to {url}");
    let mut response = AGENT
        .post(&url)
        .header("Content-Type", "text/plain; charset=utf-8")
        .header("Accept", "image/svg+xml")
        .send(source)
        .map_err(|err| format!("{url}: {err}"))?;
    let status = response.status();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| format!("{url}: {err}"))?;
    if !status.is_success() {
        let body = body.trim();
        return Err(if body.is_empty() {
            format!("{url}: {status}")
        } else {
            format!("{url}: {status}: {body}")
        });
    }

    // The cache is optional.
    let _ = std::fs::create_dir_all(cache_dir()).and_then(|()| std::fs::write(&file, &body));
    CACHE.lock().unwrap().insert(key, body.clone());
    Ok(body)
}

fn cache_dir() -> PathBuf {
    std::env::temp_dir().join("adocbook-kroki")
}
