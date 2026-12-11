mod app;
mod config;
mod format;
mod i18n;
mod nostr;
mod offer;
mod relays;
mod store;
mod telegram;
mod wizard;

use std::time::Duration;

use anyhow::{Result, bail};
use futures::StreamExt;
use nostr_sdk::prelude::*;
use tokio::sync::mpsc;
use tracing_subscriber::EnvFilter;

use crate::app::App;
use crate::config::Config;
use crate::store::Store;
use crate::telegram::Telegram;

const USAGE: &str = "usage:
  pregonero                        run the bot
  pregonero relays list            show the bootstrap relays
  pregonero relays add <wss://…>   add one
  pregonero relays remove <wss://…> remove one";

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("pregonero=info,nostr_sdk=warn")),
        )
        .init();

    match dotenvy::dotenv() {
        Ok(path) => tracing::debug!("config read from {}", path.display()),
        Err(e) if e.not_found() => {}
        Err(e) => bail!(".env: {e}"),
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => run().await,
        Some("relays") => relays_command(&args[1..]),
        Some(_) => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

/// `pregonero relays …`: edits the bootstrap relays in the database. Only whoever has the
/// server can run it, which is the whole permission model. A running bot uses the change
/// at its next reconciliation.
fn relays_command(args: &[String]) -> Result<()> {
    let store = Store::open(&config::db_path())?;
    store.seed_relays(relays::DEFAULT_RELAYS)?;
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("list") | None, _) => {
            for url in store.relays()? {
                println!("{url}");
            }
        }
        (Some("add"), Some(url)) => match relays::public_wss(url) {
            Some(url) if store.add_relay(&url)? => println!("added {url}"),
            Some(url) => println!("{url} was already there"),
            None => bail!("{url} is not a public wss:// relay"),
        },
        (Some("remove"), Some(url)) => {
            let url = relays::public_wss(url).unwrap_or_else(|| url.trim().to_string());
            if store.remove_relay(&url)? {
                println!("removed {url}");
            } else {
                bail!("{url} was not in the list");
            }
        }
        _ => println!("{USAGE}"),
    }
    Ok(())
}

async fn run() -> Result<()> {
    let cfg = Config::from_env()?;
    let store = Store::open(&cfg.db_path)?;
    store.seed_relays(relays::DEFAULT_RELAYS)?;
    let tg = Telegram::new(&cfg.telegram_token)?;

    let bot = tg.get_me().await?;
    tracing::info!("bot @{}", bot.username.as_deref().unwrap_or("?"));
    // English is the default list, for any other language.
    for lang in i18n::Lang::ALL {
        let code = (lang != i18n::Lang::En).then(|| lang.code());
        if let Err(e) = tg.set_commands(&commands(lang), code).await {
            tracing::warn!("{e:#}");
        }
    }

    let client = Client::default();
    for relay in store.relays()? {
        if let Ok(url) = RelayUrl::parse(&relay) {
            client.add_relay(url).await?;
        }
    }
    client.connect().and_wait(Duration::from_secs(10)).await;

    // Listening starts before the first reconciliation so nothing falls in between.
    let mut notifications = client.notifications();
    let (tx, mut updates) = mpsc::channel(100);
    tokio::spawn(telegram::poll_updates(cfg.telegram_token.clone(), tx));

    let reconcile_every = cfg.reconcile_every;
    let mut app = App::new(cfg, client.clone(), tg, store, bot);
    app.refresh_live().await;
    app.reconcile_all().await;

    let mut tick = tokio::time::interval(reconcile_every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tick.tick().await; // the first tick is immediate and the first round is already done

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => break,
            _ = tick.tick() => app.reconcile_all().await,
            Some(update) = updates.recv() => app.on_update(update).await,
            n = notifications.next() => match n {
                Some(ClientNotification::Event { subscription_id, event, .. }) if &subscription_id == app.live_id() => {
                    app.on_event(*event).await;
                }
                Some(ClientNotification::Shutdown) | None => break,
                Some(_) => {}
            },
        }
    }

    tracing::info!("stopping");
    client.shutdown().await;
    Ok(())
}

fn commands(lang: i18n::Lang) -> Vec<(&'static str, &'static str)> {
    match lang {
        i18n::Lang::Es => vec![
            ("nueva", "Añadir un canal"),
            ("mis", "Ver tus canales"),
            ("ajustes", "Configurar un canal"),
            ("comunidades", "Ver las comunidades"),
            ("idioma", "Cambiar el idioma"),
            ("version", "Ver la versión del bot"),
            ("cancelar", "Cancelar"),
            ("ayuda", "Ayuda"),
        ],
        i18n::Lang::En => vec![
            ("new", "Add a channel"),
            ("mine", "See your channels"),
            ("settings", "Configure a channel"),
            ("communities", "See the communities"),
            ("language", "Change the language"),
            ("version", "See the bot's version"),
            ("cancel", "Cancel"),
            ("help", "Help"),
        ],
        i18n::Lang::Pt => vec![
            ("nova", "Adicionar um canal"),
            ("meus", "Ver seus canais"),
            ("ajustes", "Configurar um canal"),
            ("comunidades", "Ver as comunidades"),
            ("idioma", "Mudar o idioma"),
            ("version", "Ver a versão do bot"),
            ("cancelar", "Cancelar"),
            ("ajuda", "Ajuda"),
        ],
    }
}
