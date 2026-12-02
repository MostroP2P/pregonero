//! Keeps every linked channel in line with its node's order book.
//!
//! Two paths do it. Live events publish and remove messages as orders change. The
//! periodic reconciliation compares what is published with what the relays say right now
//! and fixes both directions: it covers whatever happened while the bot was stopped or a
//! relay was unreachable, and NIP-40 expirations, which emit no event and are therefore
//! invisible live.
//!
//! Nodes and channels come from the database, so a channel linked through the wizard is
//! picked up on the spot: [`App::refresh_live`] widens the live subscription and
//! [`App::reconcile_node`] fills the channel, both from the same process that saved it.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::Result;
use nostr_sdk::prelude::*;

use crate::config::Config;
use crate::format;
use crate::nostr::{authentic, connected, discover_node, order_kind, pending_orders};
use crate::offer::Offer;
use crate::store::{Community, Node, Published, Store};
use crate::telegram::{Telegram, User};
use crate::wizard::Draft;

pub const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the newest revision of an order is remembered for live ordering.
const FRESHNESS_WINDOW: u64 = 7 * 24 * 3600;
/// How often a node's name and relay list are looked up again.
const NODE_REFRESH: i64 = 6 * 3600;
/// Live window when the subscription is (re)made. Anything older is covered by the
/// reconciliation that follows.
const LIVE_LOOKBACK: u64 = 300;

pub struct App {
    pub(crate) cfg: Config,
    pub(crate) client: Client,
    pub(crate) tg: Telegram,
    pub(crate) store: Store,
    /// The bot itself, for its @name in texts and its id in permission checks.
    pub(crate) bot: User,
    /// Wizards in progress, by user id. Lost on restart, which only means starting over.
    pub(crate) drafts: HashMap<i64, Draft>,
    /// Newest revision seen live per (node, order). With several relays every event
    /// arrives more than once, and a lagging relay may deliver the pending of an order
    /// after the canceled that already came through another one; without this the order
    /// would be published again.
    latest: HashMap<(String, String), u64>,
    live_id: SubscriptionId,
    live_authors: Vec<PublicKey>,
}

impl App {
    pub fn new(cfg: Config, client: Client, tg: Telegram, store: Store, bot: User) -> Self {
        Self {
            cfg,
            client,
            tg,
            store,
            bot,
            drafts: HashMap::new(),
            latest: HashMap::new(),
            live_id: SubscriptionId::new("pregonero-live"),
            live_authors: Vec::new(),
        }
    }

    pub fn live_id(&self) -> &SubscriptionId {
        &self.live_id
    }

    /// The bootstrap relays, as URLs.
    pub(crate) fn bootstrap(&self) -> Vec<RelayUrl> {
        self.store
            .relays()
            .unwrap_or_default()
            .iter()
            .filter_map(|r| RelayUrl::parse(r).ok())
            .collect()
    }

    /// A node's own relays plus the bootstrap ones.
    fn relays_of(&self, node: &Node) -> Vec<RelayUrl> {
        let mut out = self.bootstrap();
        for r in node.relays.iter().filter_map(|r| RelayUrl::parse(r).ok()) {
            if !out.contains(&r) {
                out.push(r);
            }
        }
        out
    }

    /// Listens to exactly the nodes with an active channel. Called at startup and whenever
    /// a channel is linked, removed, paused or resumed.
    pub async fn refresh_live(&mut self) {
        let nodes = self.store.nodes_in_use().unwrap_or_default();
        let mut authors: Vec<PublicKey> = nodes
            .iter()
            .filter_map(|n| PublicKey::from_hex(&n.pubkey).ok())
            .collect();
        authors.sort();
        if authors == self.live_authors {
            return;
        }

        for node in &nodes {
            connected(&self.client, &self.relays_of(node)).await;
        }
        let _ = self.client.unsubscribe(&self.live_id).await;
        self.live_authors = authors.clone();
        // An empty author list would be read as "any author": better no subscription.
        if authors.is_empty() {
            return;
        }
        let filter = Filter::new()
            .kind(order_kind())
            .authors(authors)
            .since(Timestamp::now() - LIVE_LOOKBACK);
        if let Err(e) = self
            .client
            .subscribe(filter)
            .with_id(self.live_id.clone())
            .await
        {
            tracing::error!("live subscription failed: {e}");
            // Forces a retry on the next call.
            self.live_authors.clear();
        }
    }

    pub async fn reconcile_all(&mut self) {
        let now = Timestamp::now().as_secs();
        self.latest.retain(|_, t| *t + FRESHNESS_WINDOW > now);

        // Messages left behind by a channel that was removed.
        for (node, row) in self.store.orphaned().unwrap_or_default() {
            retire(&mut self.tg, &self.store, &node, &row).await;
        }

        for node in self.store.nodes_in_use().unwrap_or_default() {
            let node = self.refresh_node(node).await;
            if let Err(e) = self.reconcile_node(&node).await {
                tracing::error!(
                    "{}: reconciliation failed: {e:#}",
                    display_name(&node, None)
                );
            }
        }
        self.refresh_live().await;
        self.refresh_directory().await;
    }

    /// Looks up again the `@name` of every visible channel and of whoever linked it, so the
    /// directory never shows an old one. A failed lookup keeps what was there.
    async fn refresh_directory(&self) {
        for c in self.store.public_communities().unwrap_or_default() {
            match usernames(&self.tg, &c).await {
                Ok((channel, admin)) => {
                    if channel != c.channel_username || admin != c.admin_username {
                        tracing::info!("{}: directory names now {channel:?}, {admin:?}", c.title);
                        if let Err(e) =
                            self.store
                                .set_usernames(c.id, channel.as_deref(), admin.as_deref())
                        {
                            tracing::error!("store: {e:#}");
                        }
                    }
                }
                Err(e) => tracing::warn!("{}: directory lookup failed: {e:#}", c.title),
            }
        }
    }

    /// Looks the node's name and relays up again if they are old. Keeps what it had when
    /// the lookup fails.
    async fn refresh_node(&mut self, node: Node) -> Node {
        let now = Timestamp::now().as_secs() as i64;
        if now - node.refreshed_at < NODE_REFRESH {
            return node;
        }
        let Ok(pk) = PublicKey::from_hex(&node.pubkey) else {
            return node;
        };
        match discover_node(&self.client, &pk, &self.bootstrap(), FETCH_TIMEOUT).await {
            Some(info) => {
                let fresh = Node {
                    pubkey: node.pubkey.clone(),
                    name: info.name.or(node.name),
                    relays: info.relays,
                    refreshed_at: now,
                };
                if let Err(e) = self.store.upsert_node(&fresh) {
                    tracing::error!("store: {e:#}");
                }
                fresh
            }
            None => node,
        }
    }

    /// Brings every active channel of one node in line. Returns how many messages it
    /// published, or `None` if no relay answered and nothing was touched.
    pub async fn reconcile_node(&mut self, node: &Node) -> Result<Option<usize>> {
        let pk = PublicKey::from_hex(&node.pubkey)?;
        let communities = self.store.active_communities_of(&node.pubkey)?;
        let Some(pending) =
            pending_orders(&self.client, &pk, &self.relays_of(node), FETCH_TIMEOUT).await
        else {
            // Each node on its own: one node's relays being down never touches another
            // node's channels, and never empties its own.
            tracing::warn!(
                "{}: no relay answered, nothing is touched",
                display_name(node, None)
            );
            return Ok(None);
        };

        let published = self.store.published_for(&node.pubkey)?;
        let (remove, publish) = plan(&communities, &published, &pending);

        for row in &remove {
            retire(&mut self.tg, &self.store, &node.pubkey, row).await;
        }
        let mut sent = 0;
        for (offer, community) in &publish {
            if announce(
                &mut self.tg,
                &self.store,
                &self.cfg.web_app,
                node,
                offer,
                community,
            )
            .await
            {
                sent += 1;
            }
        }

        tracing::info!(
            "{}: {} pending, {} published, {} removed",
            display_name(node, None),
            pending.len(),
            sent,
            remove.len()
        );
        Ok(Some(sent))
    }

    /// Rewrites the messages already posted in a channel, after its language changed.
    /// Returns how many were rewritten, or `None` if no relay answered: the orders, which
    /// the messages are made from, are not stored.
    pub async fn rewrite_channel(&mut self, community: &Community) -> Option<usize> {
        let node = self.store.node(&community.node).ok().flatten()?;
        let pk = PublicKey::from_hex(&node.pubkey).ok()?;
        let pending =
            pending_orders(&self.client, &pk, &self.relays_of(&node), FETCH_TIMEOUT).await?;
        let rows = self
            .store
            .published_in_chat(&community.chat_id)
            .unwrap_or_default();

        let mut rewritten = 0;
        for (_, row) in rows {
            // An order no longer pending is removed by the next reconciliation anyway.
            let Some(offer) = pending.get(&row.order_id) else {
                continue;
            };
            let (message, button, link) = render(&self.cfg.web_app, &node, offer, community);
            match self
                .tg
                .edit_post(
                    &row.chat_id,
                    row.message_id,
                    &message.text,
                    &message.code,
                    button,
                    &link,
                )
                .await
            {
                Ok(()) => rewritten += 1,
                Err(e) => tracing::warn!("{}: {e:#}", community.title),
            }
        }
        tracing::info!(
            "{}: {rewritten} messages rewritten in {}",
            community.title,
            community.lang.code()
        );
        Some(rewritten)
    }

    pub async fn on_event(&mut self, event: Event) {
        let hex = event.pubkey.to_hex();
        let Ok(Some(mut node)) = self.store.node(&hex) else {
            return;
        };
        let author = event.pubkey;
        let Some(offer) = authentic(&author, vec![event]).next() else {
            return;
        };

        let key = (hex.clone(), offer.order_id.clone());
        if self.latest.get(&key).is_some_and(|t| *t > offer.revised_at) {
            return;
        }
        self.latest.insert(key, offer.revised_at);

        if let Some(name) = &offer.node_name
            && node.name.as_ref() != Some(name)
        {
            let _ = self.store.set_node_name(&hex, name);
            node.name = Some(name.clone());
        }

        let communities = self.store.active_communities_of(&hex).unwrap_or_default();
        let rows = self
            .store
            .published_for_order(&hex, &offer.order_id)
            .unwrap_or_default();

        if offer.is_pending() && !offer.is_expired(Timestamp::now().as_secs()) {
            for community in communities.iter().filter(|c| c.side.accepts(offer.kind)) {
                if !rows.iter().any(|(_, r)| r.chat_id == community.chat_id) {
                    announce(
                        &mut self.tg,
                        &self.store,
                        &self.cfg.web_app,
                        &node,
                        &offer,
                        community,
                    )
                    .await;
                }
            }
        } else {
            for (_, row) in &rows {
                // A paused channel is left alone until the bot has its rights back; any
                // other, including one no longer linked, is cleaned.
                let paused =
                    matches!(self.store.community_by_chat(&row.chat_id), Ok(Some(c)) if !c.active);
                if !paused {
                    retire(&mut self.tg, &self.store, &hex, row).await;
                }
            }
        }
    }
}

/// What to remove and what to publish so that a node's active channels show exactly its
/// pending orders. Publications come oldest first, so the newest order ends up at the
/// bottom.
pub fn plan<'a>(
    communities: &'a [Community],
    published: &[Published],
    pending: &'a HashMap<String, Offer>,
) -> (Vec<Published>, Vec<(&'a Offer, &'a Community)>) {
    let mut wanted: Vec<(&Offer, &Community)> = pending
        .values()
        .flat_map(|o| {
            communities
                .iter()
                .filter(|c| c.side.accepts(o.kind))
                .map(move |c| (o, c))
        })
        .collect();
    wanted.sort_by(|a, b| {
        (a.0.revised_at, &a.0.order_id, &a.1.chat_id).cmp(&(
            b.0.revised_at,
            &b.0.order_id,
            &b.1.chat_id,
        ))
    });

    let wanted_keys: HashSet<(&str, &str)> = wanted
        .iter()
        .map(|(o, c)| (o.order_id.as_str(), c.chat_id.as_str()))
        .collect();
    let have_keys: HashSet<(&str, &str)> = published
        .iter()
        .map(|p| (p.order_id.as_str(), p.chat_id.as_str()))
        .collect();

    let remove = published
        .iter()
        .filter(|p| !wanted_keys.contains(&(p.order_id.as_str(), p.chat_id.as_str())))
        .cloned()
        .collect();
    let publish = wanted
        .into_iter()
        .filter(|(o, c)| !have_keys.contains(&(o.order_id.as_str(), c.chat_id.as_str())))
        .collect();
    (remove, publish)
}

/// The node's name for messages: from the order if it carries one, else the stored one,
/// else its shortened npub.
pub fn display_name(node: &Node, offer: Option<&Offer>) -> String {
    offer
        .and_then(|o| o.node_name.clone())
        .or_else(|| node.name.clone())
        .unwrap_or_else(|| short_npub(&node.pubkey))
}

/// "npub1abcdef…wxyz".
pub fn short_npub(hex: &str) -> String {
    match PublicKey::from_hex(hex)
        .ok()
        .and_then(|pk| pk.to_bech32().ok())
    {
        Some(npub) if npub.len() > 16 => format!("{}…{}", &npub[..11], &npub[npub.len() - 4..]),
        Some(npub) => npub,
        None => hex.chars().take(12).collect(),
    }
}

/// Posts one order in one channel and remembers it. True if it went out.
/// An order's message for one channel: text, button text and button link.
fn render(
    web_app: &str,
    node: &Node,
    offer: &Offer,
    community: &Community,
) -> (format::Message, &'static str, String) {
    let message = format::message(
        offer,
        &display_name(node, Some(offer)),
        community.lang,
        community.links,
    );
    let button = format::button(offer, community.lang);
    let link = offer.link(web_app, &node.pubkey, &node.relays);
    (message, button, link)
}

async fn announce(
    tg: &mut Telegram,
    store: &Store,
    web_app: &str,
    node: &Node,
    offer: &Offer,
    community: &Community,
) -> bool {
    let (message, button, link) = render(web_app, node, offer, community);

    match tg
        .post(
            &community.chat_id,
            &message.text,
            &message.code,
            button,
            &link,
        )
        .await
    {
        Ok(message_id) => {
            tracing::info!("order {} published in {}", offer.order_id, community.title);
            if let Err(e) = store.insert_published(
                &node.pubkey,
                &offer.order_id,
                &community.chat_id,
                message_id,
            ) {
                // The message is out but not remembered: it would never be removed.
                tracing::error!(
                    "store: {e:#}; message {message_id} in {} must be removed by hand",
                    community.title
                );
            }
            true
        }
        // Not stored, so the next reconciliation tries again.
        Err(e) => {
            tracing::error!("{e:#}");
            false
        }
    }
}

/// The channel's `@name`, and that of whoever linked it while they still administer it.
pub(crate) async fn usernames(
    tg: &Telegram,
    c: &Community,
) -> Result<(Option<String>, Option<String>)> {
    let channel = tg.get_chat(&c.chat_id).await?.username;
    let member = tg.get_chat_member(&c.chat_id, c.created_by).await?;
    let admin = member.is_admin().then_some(member.user.username).flatten();
    Ok((channel, admin))
}

pub(crate) async fn retire(tg: &mut Telegram, store: &Store, node: &str, row: &Published) {
    match tg.delete(&row.chat_id, row.message_id).await {
        Ok(()) => {
            tracing::info!("order {} removed from {}", row.order_id, row.chat_id);
            if let Err(e) = store.remove_published(node, &row.order_id, &row.chat_id) {
                tracing::error!("store: {e:#}");
            }
        }
        // Kept, so the next reconciliation tries again.
        Err(e) => tracing::warn!("{e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::offer::tests::offer;
    use crate::store::{Links, Side};

    fn community(chat_id: &str, side: Side) -> Community {
        Community {
            id: 1,
            chat_id: chat_id.into(),
            title: chat_id.into(),
            node: "n".into(),
            side,
            lang: Lang::Es,
            created_by: 1,
            active: true,
            links: Links::Text,
            public_since: None,
            channel_username: None,
            admin_username: None,
        }
    }

    fn row(order_id: &str, chat_id: &str) -> Published {
        Published {
            order_id: order_id.into(),
            chat_id: chat_id.into(),
            message_id: 1,
        }
    }

    #[test]
    fn publishes_missing_and_removes_gone() {
        // offer() builds sell orders.
        let communities = [
            community("-sell", Side::Sell),
            community("-all", Side::All),
            community("-buy", Side::Buy),
        ];
        let pending: HashMap<String, Offer> =
            [offer("new", "pending", 2), offer("kept", "pending", 1)]
                .into_iter()
                .map(|o| (o.order_id.clone(), o))
                .collect();
        let published = vec![
            row("kept", "-sell"),
            row("kept", "-all"),
            row("gone", "-sell"),
            row("kept", "-buy"),
        ];

        let (remove, publish) = plan(&communities, &published, &pending);

        assert_eq!(remove, vec![row("gone", "-sell"), row("kept", "-buy")]);
        let publish: Vec<(&str, &str)> = publish
            .iter()
            .map(|(o, c)| (o.order_id.as_str(), c.chat_id.as_str()))
            .collect();
        assert_eq!(publish, [("new", "-all"), ("new", "-sell")]);
    }

    #[test]
    fn empty_book_removes_everything() {
        // Only an answered empty book gets here; "nobody answered" never reaches plan().
        let communities = [community("-sell", Side::Sell)];
        let none = HashMap::new();
        let (remove, publish) = plan(&communities, &[row("a", "-sell")], &none);
        assert_eq!(remove.len(), 1);
        assert!(publish.is_empty());
    }

    #[test]
    fn short_npub_is_short() {
        let hex = Keys::generate().public_key().to_hex();
        let s = short_npub(&hex);
        assert!(
            s.starts_with("npub1") && s.contains('…') && s.chars().count() == 16,
            "{s}"
        );
    }
}
