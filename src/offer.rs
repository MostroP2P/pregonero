//! An order as published by mostrod in a kind 38383 event (NIP-69), reduced to what the
//! channel message needs.
//!
//! Parsing works on plain `Vec<String>` tags so the logic can be tested without building
//! and signing Nostr events.

use std::collections::HashMap;
use std::str::FromStr;

use mostro_core::order::{Kind as OrderKind, Status};
use nostr_sdk::prelude::Event;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

/// What `encodeURIComponent` leaves alone. The `mostro:` reference goes inside a query
/// parameter, so `?`, `&`, `=` and `,` must all be escaped.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

#[derive(Debug, Clone, PartialEq)]
pub enum FiatAmount {
    Fixed(String),
    Range(String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rating {
    /// Average, from 0 to 5.
    pub average: f64,
    pub reviews: u64,
    pub days: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub order_id: String,
    /// `None` for a status this version of mostro-core does not know.
    pub status: Option<Status>,
    pub kind: OrderKind,
    pub fiat_code: String,
    pub fiat_amount: FiatAmount,
    /// 0 for market-price orders and for range orders.
    pub sats: u64,
    pub premium: f64,
    pub payment_methods: Vec<String>,
    pub rating: Option<Rating>,
    /// mostrod's `source` tag: `mostro:<id>?relays=…&mostro=<pubkey>`. Already checked to
    /// point at this order and this node.
    pub source: Option<String>,
    /// NIP-40 expiration.
    pub expiration: Option<u64>,
    /// `created_at` of the event, i.e. of this revision. It moves on every status change,
    /// which is what ordering revisions needs.
    pub revised_at: u64,
    /// Instance name from the `y` tag, `["y", "mostro", "<name>"]`. Absent when the node
    /// has no name configured.
    pub node_name: Option<String>,
}

impl Offer {
    pub fn from_event(event: &Event) -> Option<Self> {
        let tags: Vec<Vec<String>> = event.tags.iter().map(|t| t.as_slice().to_vec()).collect();
        Self::from_tags(&tags, event.created_at.as_secs(), &event.pubkey.to_hex())
    }

    /// `None` when the event lacks what a message needs (id, side, currency, amount).
    pub fn from_tags(tags: &[Vec<String>], revised_at: u64, mostro_hex: &str) -> Option<Self> {
        let first = |name: &str| -> Option<&str> {
            tags.iter()
                .rev() // the last repetition wins, as a map built from the tags would do
                .find(|t| t.len() > 1 && t[0] == name)
                .map(|t| t[1].trim())
        };

        let order_id = first("d").filter(|s| !s.is_empty())?.to_string();
        let kind = OrderKind::from_str(first("k")?).ok()?;
        let status = first("s").and_then(|s| Status::from_str(s).ok());
        let fiat_code = first("f").filter(|s| !s.is_empty())?.to_uppercase();

        let fa: Vec<&str> = tags
            .iter()
            .rev()
            .find(|t| t.first().is_some_and(|n| n == "fa"))
            .map(|t| t[1..].iter().map(|s| s.trim()).collect())
            .unwrap_or_default();
        let fiat_amount = match fa.as_slice() {
            [one] => FiatAmount::Fixed(one.to_string()),
            [min, max, ..] => FiatAmount::Range(min.to_string(), max.to_string()),
            [] => return None,
        };

        let payment_methods = tags
            .iter()
            .filter(|t| t.first().is_some_and(|n| n == "pm"))
            .flat_map(|t| t[1..].iter())
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .collect();

        Some(Self {
            sats: first("amt").and_then(|s| s.parse().ok()).unwrap_or(0),
            premium: first("premium").and_then(|s| s.parse().ok()).unwrap_or(0.0),
            rating: first("rating").and_then(parse_rating),
            source: first("source")
                .filter(|s| source_is_ours(s, &order_id, mostro_hex))
                .map(String::from),
            expiration: first("expiration").and_then(|s| s.parse().ok()),
            node_name: node_name(tags),
            order_id,
            status,
            kind,
            fiat_code,
            fiat_amount,
            payment_methods,
            revised_at,
        })
    }

    pub fn is_pending(&self) -> bool {
        self.status == Some(Status::Pending)
    }

    pub fn is_expired(&self, now: u64) -> bool {
        self.expiration.is_some_and(|e| e <= now)
    }

    /// Link that opens this very order in the web client.
    ///
    /// mostrod's `source` tag is used as is when present: the relays inside it are the
    /// daemon's, and rebuilding them from our config would break the link the day they
    /// change. Only nodes older than mostrod 0.19.0 lack it; for those it is built from
    /// the configured relays.
    pub fn link(&self, web_app: &str, mostro_hex: &str, relays: &[String]) -> String {
        let reference = self.source.clone().unwrap_or_else(|| {
            format!(
                "mostro:{}?relays={}&mostro={}",
                self.order_id,
                relays.join(","),
                mostro_hex
            )
        });
        format!(
            "{web_app}?link={}",
            utf8_percent_encode(&reference, COMPONENT)
        )
    }
}

/// The instance name mostrod puts after "mostro" in the `y` tag, of orders and of its info
/// event alike.
pub fn node_name(tags: &[Vec<String>]) -> Option<String> {
    tags.iter()
        .find(|t| t.first().is_some_and(|n| n == "y") && t.get(1).is_some_and(|p| p == "mostro"))
        .and_then(|t| t.get(2))
        .map(|n| n.trim().chars().take(40).collect::<String>())
        .filter(|n| !n.is_empty())
}

/// mostrod writes the tag as the JSON text `["rating", {...}]`. A bare object is accepted
/// too, in case a future version drops the wrapper.
fn parse_rating(raw: &str) -> Option<Rating> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let obj = match &value {
        Value::Array(items) => items.get(1)?,
        other => other,
    };
    Some(Rating {
        average: obj.get("total_rating")?.as_f64()?,
        reviews: obj.get("total_reviews")?.as_u64()?,
        days: obj.get("days").and_then(Value::as_u64).unwrap_or(0),
    })
}

/// Only a `source` pointing at this same order and at this node is published. The link
/// ends up in an open channel; it cannot lead wherever an event says.
fn source_is_ours(source: &str, order_id: &str, mostro_hex: &str) -> bool {
    let Ok(url) = url::Url::parse(source) else {
        return false;
    };
    // mostrod writes `mostro:<id>?…`, with the id in the path. `mostro://<id>` would put it
    // in the host: not what mostrod produces, so not ours.
    if url.scheme() != "mostro" || url.has_host() || url.path() != order_id {
        return false;
    }
    // Exactly one `mostro=` and it is ours. The app keeps the last one, so "ours appears
    // somewhere" would let `mostro=<ours>&mostro=<other>` through.
    let nodes: Vec<String> = url
        .query_pairs()
        .filter(|(k, _)| k == "mostro")
        .map(|(_, v)| v.into_owned())
        .collect();
    nodes == [mostro_hex]
}

/// From a mix of events of one node, possibly repeated across relays and some of them
/// stale, the orders that are pending right now.
///
/// Per order the newest revision wins, whoever delivered it: if one relay still says
/// pending and another already has the later canceled, the order is canceled. Orders
/// expired by NIP-40 are dropped too, because one relay that does not purge them is enough
/// to bring them back.
pub fn pending_now(offers: impl IntoIterator<Item = Offer>, now: u64) -> HashMap<String, Offer> {
    let mut latest: HashMap<String, Offer> = HashMap::new();
    for offer in offers {
        match latest.get(&offer.order_id) {
            Some(prev) if prev.revised_at >= offer.revised_at => {}
            _ => {
                latest.insert(offer.order_id.clone(), offer);
            }
        }
    }
    latest.retain(|_, o| o.is_pending() && !o.is_expired(now));
    latest
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const NODE: &str = "aa00000000000000000000000000000000000000000000000000000000000000";

    pub fn tags(pairs: &[&[&str]]) -> Vec<Vec<String>> {
        pairs
            .iter()
            .map(|t| t.iter().map(|s| s.to_string()).collect())
            .collect()
    }

    pub fn offer(id: &str, status: &str, revised_at: u64) -> Offer {
        Offer::from_tags(
            &tags(&[
                &["d", id],
                &["k", "sell"],
                &["s", status],
                &["f", "eur"],
                &["fa", "50", "200"],
                &["amt", "0"],
            ]),
            revised_at,
            NODE,
        )
        .unwrap()
    }

    #[test]
    fn parses_mostrod_tags() {
        let rating = r#"["rating",{"total_reviews":35,"total_rating":4.8,"days":300}]"#;
        let source = format!("mostro:abc?relays=wss://r1,wss://r2&mostro={NODE}");
        let o = Offer::from_tags(
            &tags(&[
                &["d", "abc"],
                &["k", "sell"],
                &["s", "pending"],
                &["f", "eur"],
                &["amt", "100000"],
                &["fa", "50"],
                &["pm", "Bizum", "SEPA"],
                &["premium", "2"],
                &["rating", rating],
                &["source", &source],
                &["expiration", "1700000000"],
            ]),
            10,
            NODE,
        )
        .unwrap();

        assert_eq!(o.kind, OrderKind::Sell);
        assert!(o.is_pending());
        assert_eq!(o.fiat_code, "EUR");
        assert_eq!(o.fiat_amount, FiatAmount::Fixed("50".into()));
        assert_eq!(o.sats, 100_000);
        assert_eq!(o.payment_methods, ["Bizum", "SEPA"]);
        assert_eq!(o.premium, 2.0);
        assert_eq!(
            o.rating,
            Some(Rating {
                average: 4.8,
                reviews: 35,
                days: 300
            })
        );
        assert_eq!(o.source.as_deref(), Some(source.as_str()));
        assert!(o.is_expired(1_700_000_000));
        assert_eq!(o.node_name, None);
        assert_eq!(
            node_name(&tags(&[&["y", "mostro", " Kmbalache "]])).as_deref(),
            Some("Kmbalache")
        );
        assert_eq!(node_name(&tags(&[&["y", "mostro"]])), None);
        assert!(!o.is_expired(1_699_999_999));
    }

    #[test]
    fn range_and_missing_essentials() {
        assert_eq!(
            offer("x", "pending", 1).fiat_amount,
            FiatAmount::Range("50".into(), "200".into())
        );
        assert!(
            Offer::from_tags(
                &tags(&[&["k", "sell"], &["f", "EUR"], &["fa", "5"]]),
                1,
                NODE
            )
            .is_none()
        );
        assert!(
            Offer::from_tags(
                &tags(&[&["d", "x"], &["k", "swap"], &["f", "EUR"], &["fa", "5"]]),
                1,
                NODE
            )
            .is_none()
        );
    }

    #[test]
    fn rejects_foreign_sources() {
        let ok = format!("mostro:abc?relays=wss://r&mostro={NODE}");
        assert!(source_is_ours(&ok, "abc", NODE));
        // another order
        assert!(!source_is_ours(&ok, "xyz", NODE));
        // another node, or ours followed by another one
        let other = "bb".repeat(32);
        assert!(!source_is_ours(
            &format!("mostro:abc?mostro={other}"),
            "abc",
            NODE
        ));
        assert!(!source_is_ours(
            &format!("mostro:abc?mostro={NODE}&mostro={other}"),
            "abc",
            NODE
        ));
        // id in the host
        assert!(!source_is_ours(
            &format!("mostro://abc?mostro={NODE}"),
            "abc",
            NODE
        ));
        assert!(!source_is_ours(
            &format!("https://evil.example/abc?mostro={NODE}"),
            "abc",
            NODE
        ));
    }

    #[test]
    fn link_uses_source_or_builds_one() {
        let mut o = offer("abc", "pending", 1);
        let built = o.link(
            "https://w/#/order_link",
            NODE,
            &["wss://r1".into(), "wss://r2".into()],
        );
        assert_eq!(
            built,
            format!(
                "https://w/#/order_link?link=mostro%3Aabc%3Frelays%3Dwss%3A%2F%2Fr1%2Cwss%3A%2F%2Fr2%26mostro%3D{NODE}"
            )
        );

        o.source = Some(format!("mostro:abc?relays=wss://d&mostro={NODE}"));
        assert!(
            o.link("https://w/#/order_link", NODE, &[])
                .contains("wss%3A%2F%2Fd")
        );
    }

    #[test]
    fn newest_revision_wins_across_relays() {
        let events = vec![
            offer("a", "pending", 10),
            offer("a", "canceled", 20), // a fresher relay
            offer("a", "pending", 10),  // a stale one, delivered last
            offer("b", "pending", 5),
            offer("c", "in-progress", 5),
        ];
        let pending = pending_now(events, 100);
        assert_eq!(pending.keys().collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn expired_orders_are_not_pending() {
        let mut o = offer("a", "pending", 1);
        o.expiration = Some(50);
        assert!(pending_now([o.clone()], 49).contains_key("a"));
        assert!(pending_now([o], 50).is_empty());
    }
}
