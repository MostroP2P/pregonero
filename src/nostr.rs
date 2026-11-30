//! What pregonero asks Nostr: a node's pending orders, telling "there are none" apart from
//! "nobody answered", and who a node is (name and relays).
//!
//! `Client::fetch_events` cannot be used for this: it returns an empty set both when the
//! relays have nothing and when none of them replied before the timeout. Confusing the two
//! would empty the channel during a relay outage, so the request is followed by hand and
//! only relays that sent EOSE count as having answered.

use std::collections::HashSet;
use std::time::Duration;

use futures::StreamExt;
use mostro_core::prelude::{NOSTR_INFO_EVENT_KIND, NOSTR_ORDER_EVENT_KIND};
use nostr_sdk::prelude::*;

use crate::offer::{Offer, node_name, pending_now};
use crate::relays::public_wss;

/// How long a relay that is not connected yet gets before a request goes without it.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

pub fn order_kind() -> Kind {
    Kind::Custom(NOSTR_ORDER_EVENT_KIND)
}

/// Events from `relays` matching `filter`, keeping only those of the relays that reached
/// EOSE. `None` if none did.
async fn fetch(
    client: &Client,
    relays: &[RelayUrl],
    filter: Filter,
    timeout: Duration,
) -> Option<Vec<Event>> {
    // Only relays that are connected are asked. One that refuses connections (a 503, a
    // dead host) would otherwise hold every request up until the timeout.
    let relays = connected(client, relays).await;
    if relays.is_empty() {
        return None;
    }

    // Listen before asking, or a fast relay could answer before anyone is listening.
    let mut notifications = client.notifications();
    let id = SubscriptionId::generate();
    let targets: Vec<(RelayUrl, Vec<Filter>)> = relays
        .iter()
        .map(|r| (r.clone(), vec![filter.clone()]))
        .collect();

    let auto_close = SubscribeAutoCloseOptions::default()
        .exit_policy(ReqExitPolicy::ExitOnEOSE)
        .timeout(Some(timeout));
    let output = match client
        .subscribe(targets)
        .with_id(id.clone())
        .close_on(auto_close)
        .await
    {
        Ok(o) => o,
        Err(e) => {
            tracing::warn!("could not send REQ: {e}");
            return None;
        }
    };
    let asked: HashSet<RelayUrl> = output.success.into_keys().collect();
    if asked.is_empty() {
        return None;
    }

    let mut answered: HashSet<RelayUrl> = HashSet::new();
    let mut events: Vec<(RelayUrl, Event)> = Vec::new();
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    while answered.len() < asked.len() {
        tokio::select! {
            _ = &mut deadline => break,
            n = notifications.next() => match n {
                Some(ClientNotification::Message { relay_url, message }) => match *message {
                    RelayMessage::Event { subscription_id, event } if *subscription_id == id => {
                        events.push((relay_url, event.into_owned()));
                    }
                    RelayMessage::EndOfStoredEvents(sub) if *sub == id => {
                        answered.insert(relay_url);
                    }
                    _ => {}
                },
                Some(ClientNotification::Shutdown) | None => break,
                Some(_) => {}
            },
        }
    }

    for relay in asked.difference(&answered) {
        tracing::warn!("{relay} did not answer in {}s", timeout.as_secs());
    }
    if answered.is_empty() {
        return None;
    }
    Some(
        events
            .into_iter()
            .filter(|(r, _)| answered.contains(r))
            .map(|(_, e)| e)
            .collect(),
    )
}

/// The relays among `relays` that are connected, adding to the pool and connecting those
/// that are not there yet.
pub async fn connected(client: &Client, relays: &[RelayUrl]) -> Vec<RelayUrl> {
    let mut out = Vec::with_capacity(relays.len());
    for url in relays {
        if let Err(e) = client.add_relay(url).await {
            tracing::warn!("{url}: {e}");
            continue;
        }
        if !is_connected(client, url).await {
            let _ = client.try_connect_relay(url, CONNECT_TIMEOUT).await;
        }
        if is_connected(client, url).await {
            out.push(url.clone());
        } else {
            tracing::warn!("{url} is not connected, asking without it");
        }
    }
    out
}

async fn is_connected(client: &Client, url: &RelayUrl) -> bool {
    matches!(client.relay(url).await, Ok(Some(r)) if r.status().is_connected())
}

/// What pregonero learns about a node before linking it.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeInfo {
    pub name: Option<String>,
    /// Its NIP-65 relays, public `wss://` only. Empty if it publishes no list.
    pub relays: Vec<String>,
}

/// Looks the node up on `bootstrap`. `None` if nothing shows it is a Mostro node: neither
/// its info event (kind 38385) nor any order.
///
/// The name comes from the `y` tag of the info event, or of an order if there is no info
/// event. The relays come from its NIP-65 list, which mostrod publishes periodically.
pub async fn discover_node(
    client: &Client,
    node: &PublicKey,
    bootstrap: &[RelayUrl],
    timeout: Duration,
) -> Option<NodeInfo> {
    let filter = Filter::new()
        .author(*node)
        .kinds([Kind::RelayList, Kind::Custom(NOSTR_INFO_EVENT_KIND)]);
    let mut events: Vec<Event> = fetch(client, bootstrap, filter, timeout)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.pubkey == *node && e.verify().is_ok())
        .collect();
    events.sort_by_key(|e| std::cmp::Reverse(e.created_at));

    let tags_of =
        |e: &Event| -> Vec<Vec<String>> { e.tags.iter().map(|t| t.as_slice().to_vec()).collect() };

    let info = events
        .iter()
        .find(|e| e.kind == Kind::Custom(NOSTR_INFO_EVENT_KIND));
    let mut name = info.and_then(|e| node_name(&tags_of(e)));

    if info.is_none() {
        // No info event: an order is proof enough, and carries the name too.
        let any_order = Filter::new().author(*node).kind(order_kind()).limit(1);
        let orders = fetch(client, bootstrap, any_order, timeout)
            .await
            .unwrap_or_default();
        let order = orders
            .iter()
            .find(|e| e.pubkey == *node && e.verify().is_ok())?;
        name = node_name(&tags_of(order));
    }

    let relays = events
        .iter()
        .find(|e| e.kind == Kind::RelayList)
        .map(|e| relay_list(&tags_of(e)))
        .unwrap_or_default();

    Some(NodeInfo { name, relays })
}

/// `r` tags of a NIP-65 list, keeping only public `wss://` relays, without repeats.
fn relay_list(tags: &[Vec<String>]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for url in tags
        .iter()
        .filter(|t| t.first().is_some_and(|n| n == "r"))
        .filter_map(|t| t.get(1))
    {
        if let Some(url) = public_wss(url)
            && !out.contains(&url)
        {
            out.push(url);
        }
    }
    out
}

/// The node's orders that are pending right now, or `None` if no relay answered.
///
/// Two rounds. The first asks for `#s=pending` with no `since`: order events are
/// addressable, relays keep only the last one per order, so that is the current state.
/// Without the status filter relays return the whole history and cut it at their default
/// limit, leaving live orders out. But a lagging relay may still say pending for an order
/// another one already has canceled, and the status filter hides exactly that newer
/// version; so the candidates are asked for again by `#d` without filtering by status.
pub async fn pending_orders(
    client: &Client,
    mostro: &PublicKey,
    relays: &[RelayUrl],
    timeout: Duration,
) -> Option<std::collections::HashMap<String, Offer>> {
    let base = Filter::new().kind(order_kind()).author(*mostro);
    let first = base
        .clone()
        .custom_tag(SingleLetterTag::LOWERCASE_S, "pending")
        .limit(5000);
    let events = fetch(client, relays, first, timeout).await?;

    let mut offers: Vec<Offer> = authentic(mostro, events).collect();
    let candidates: Vec<String> = pending_now(offers.clone(), Timestamp::now().as_secs())
        .into_keys()
        .collect();

    if !candidates.is_empty() {
        let confirm = base.identifiers(candidates);
        // If this round fails the first one still stands: it can only err on the side of
        // keeping a message a few more minutes, never of removing a live order.
        if let Some(more) = fetch(client, relays, confirm, timeout).await {
            offers.extend(authentic(mostro, more));
        }
    }

    Some(pending_now(offers, Timestamp::now().as_secs()))
}

/// The relay applies the `authors` filter, and the relay is precisely who is not trusted.
/// nostr-sdk already checks id and signature of every event it receives; the author is
/// checked here.
pub fn authentic(mostro: &PublicKey, events: Vec<Event>) -> impl Iterator<Item = Offer> + '_ {
    events
        .into_iter()
        .filter(move |e| e.pubkey == *mostro && e.kind == order_kind() && e.verify().is_ok())
        .filter_map(|e| Offer::from_event(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(3);

    fn order(keys: &Keys, id: &str, status: &str, at: u64) -> Event {
        let tags = [
            ["d", id],
            ["k", "sell"],
            ["s", status],
            ["f", "EUR"],
            ["fa", "50"],
        ]
        .into_iter()
        .map(|t| Tag::parse(t).unwrap());
        EventBuilder::new(order_kind(), "")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
    }

    async fn relay_with(events: Vec<Event>) -> (LocalRelay, RelayUrl) {
        let relay = LocalRelay::new();
        relay.run().await.unwrap();
        for e in events {
            relay.add_event(e).await.unwrap();
        }
        let url = relay.url().await;
        (relay, url)
    }

    async fn client(relays: &[RelayUrl]) -> Client {
        let client = Client::default();
        for r in relays {
            client.add_relay(r).await.unwrap();
        }
        client.connect().and_wait(TIMEOUT).await;
        client
    }

    fn ids(pending: &std::collections::HashMap<String, Offer>) -> Vec<&str> {
        let mut ids: Vec<&str> = pending.keys().map(String::as_str).collect();
        ids.sort();
        ids
    }

    #[tokio::test]
    async fn empty_book_is_an_answer() {
        let node = Keys::generate();
        let (_r, url) = relay_with(vec![]).await;
        let client = client(std::slice::from_ref(&url)).await;
        let pending = pending_orders(&client, &node.public_key(), &[url], TIMEOUT).await;
        assert_eq!(pending.map(|p| p.len()), Some(0));
    }

    #[tokio::test]
    async fn silence_is_not_an_empty_book() {
        let node = Keys::generate();
        // Nothing listens there.
        let url = RelayUrl::parse("ws://127.0.0.1:9").unwrap();
        let client = client(std::slice::from_ref(&url)).await;
        assert!(
            pending_orders(&client, &node.public_key(), &[url], TIMEOUT)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn only_pending_orders_of_the_node() {
        let node = Keys::generate();
        let stranger = Keys::generate();
        let (_r, url) = relay_with(vec![
            order(&node, "a", "pending", 10),
            order(&node, "b", "pending", 10),
            order(&node, "c", "success", 10),
            order(&stranger, "d", "pending", 10),
        ])
        .await;
        let client = client(std::slice::from_ref(&url)).await;
        let pending = pending_orders(&client, &node.public_key(), &[url], TIMEOUT)
            .await
            .unwrap();
        assert_eq!(ids(&pending), ["a", "b"]);
    }

    #[tokio::test]
    async fn a_lagging_relay_does_not_bring_back_a_canceled_order() {
        let node = Keys::generate();
        let (_r1, stale) = relay_with(vec![
            order(&node, "a", "pending", 10),
            order(&node, "b", "pending", 10),
        ])
        .await;
        let (_r2, fresh) = relay_with(vec![order(&node, "a", "canceled", 20)]).await;
        let relays = [stale, fresh];
        let client = client(&relays).await;
        let pending = pending_orders(&client, &node.public_key(), &relays, TIMEOUT)
            .await
            .unwrap();
        assert_eq!(ids(&pending), ["b"]);
    }

    #[tokio::test]
    async fn a_silent_relay_does_not_hide_the_ones_that_answer() {
        let node = Keys::generate();
        let (_r, up) = relay_with(vec![order(&node, "a", "pending", 10)]).await;
        let down = RelayUrl::parse("ws://127.0.0.1:9").unwrap();
        let relays = [up, down];
        let client = client(&relays).await;
        let pending = pending_orders(&client, &node.public_key(), &relays, TIMEOUT)
            .await
            .unwrap();
        assert_eq!(ids(&pending), ["a"]);
    }

    fn event(keys: &Keys, kind: Kind, tags: &[&[&str]]) -> Event {
        let tags = tags.iter().map(|t| Tag::parse(t.iter().copied()).unwrap());
        EventBuilder::new(kind, "")
            .tags(tags)
            .finalize(keys)
            .unwrap()
    }

    #[tokio::test]
    async fn discovers_name_and_public_relays() {
        let node = Keys::generate();
        let hex = node.public_key().to_hex();
        let (_r, url) = relay_with(vec![
            event(
                &node,
                Kind::Custom(NOSTR_INFO_EVENT_KIND),
                &[&["d", &hex], &["y", "mostro", "Kmbalache"], &["z", "info"]],
            ),
            event(
                &node,
                Kind::RelayList,
                &[
                    &["r", "wss://relay.example.com/"],
                    &["r", "ws://127.0.0.1:7777"],
                    &["r", "wss://relay.example.com"],
                ],
            ),
        ])
        .await;
        let client = client(std::slice::from_ref(&url)).await;
        let info = discover_node(&client, &node.public_key(), &[url], TIMEOUT)
            .await
            .unwrap();
        assert_eq!(info.name.as_deref(), Some("Kmbalache"));
        assert_eq!(info.relays, ["wss://relay.example.com"]);
    }

    #[tokio::test]
    async fn an_order_is_proof_enough() {
        let node = Keys::generate();
        let with_name = event(
            &node,
            order_kind(),
            &[&["d", "a"], &["s", "pending"], &["y", "mostro", "N"]],
        );
        let (_r, url) = relay_with(vec![with_name]).await;
        let client = client(std::slice::from_ref(&url)).await;
        let info = discover_node(&client, &node.public_key(), &[url], TIMEOUT)
            .await
            .unwrap();
        assert_eq!(info.name.as_deref(), Some("N"));
        assert!(info.relays.is_empty());
    }

    #[tokio::test]
    async fn an_unknown_key_is_not_a_node() {
        let (_r, url) = relay_with(vec![]).await;
        let client = client(std::slice::from_ref(&url)).await;
        assert!(
            discover_node(&client, &Keys::generate().public_key(), &[url], TIMEOUT)
                .await
                .is_none()
        );
    }
}
