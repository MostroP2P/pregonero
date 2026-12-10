//! Configuration, read from the environment (and from `.env`, loaded in `main`).
//!
//! Only the Telegram token is required. Channels and nodes are linked by their admins
//! through the bot and live in the database; relays live there too.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};

const DEFAULT_WEB_APP: &str = "https://app.mostro.network/#/order_link";
const DEFAULT_DB: &str = "pregonero.db";
const DEFAULT_RECONCILE_SECS: u64 = 300;

#[derive(Debug)]
pub struct Config {
    pub telegram_token: String,
    pub db_path: PathBuf,
    pub reconcile_every: Duration,
    /// Web client that opens a single order from its `mostro:` reference. The `#/` is not
    /// decorative: the Flutter web build uses hash routing, without it the route never
    /// reaches the app's router.
    pub web_app: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let telegram_token = match std::env::var("TELEGRAM_TOKEN") {
            Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
            _ => bail!("TELEGRAM_TOKEN is not set"),
        };

        let reconcile_secs = match std::env::var("PREGONERO_RECONCILE_SECS") {
            Ok(v) => v.parse::<u64>().ok().filter(|s| *s > 0).with_context(|| {
                format!("PREGONERO_RECONCILE_SECS must be a positive number of seconds, not {v:?}")
            })?,
            Err(_) => DEFAULT_RECONCILE_SECS,
        };

        Ok(Self {
            telegram_token,
            db_path: db_path(),
            reconcile_every: Duration::from_secs(reconcile_secs),
            web_app: std::env::var("MOSTRO_WEB_APP")
                .unwrap_or_else(|_| DEFAULT_WEB_APP.to_string()),
        })
    }
}

/// Also used by the `relays` subcommand, which needs no token.
pub fn db_path() -> PathBuf {
    std::env::var("PREGONERO_DB")
        .unwrap_or_else(|_| DEFAULT_DB.to_string())
        .into()
}
