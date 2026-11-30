//! Channel message for an order, in plain text, line for line as lnp2pBot published them
//! (its `buildDescription` and `publishSellOrderMessage`), in the channel's language.
//!
//! The text speaks as the maker ("Vendiendo sats") and the button as the taker ("Comprar
//! satoshis"). Plain text means nothing coming from the event has to be escaped.
//!
//! "Tiene N operaciones exitosas" uses the number of reviews: Mostro publishes no count of
//! completed trades, and a review can only be left once a trade has finished. Rating is
//! optional, so the figure may fall short but never overstates.

use mostro_core::order::Kind as OrderKind;

use crate::i18n::{Lang, Post, fill};
use crate::offer::{FiatAmount, Offer, Rating};

const HEADER: &str = "⚡️🍊⚡️🧌";

/// `node` is the name shown next to the header, so readers always see which node the order
/// comes from.
pub fn message(offer: &Offer, node: &str, lang: Lang) -> String {
    let t = lang.post();
    let sell = offer.kind == OrderKind::Sell;
    let mut lines = vec![format!("{HEADER} {node}")];

    lines.push(if offer.sats > 0 {
        let amount = thousands(offer.sats, t);
        fill(
            if sell {
                t.selling_amount
            } else {
                t.buying_amount
            },
            &[("amount", &amount)],
        )
    } else {
        // Market and range orders have no sats amount until taken.
        (if sell { t.selling } else { t.buying }).to_string()
    });

    let amount = match &offer.fiat_amount {
        FiatAmount::Fixed(a) => fiat(a, t),
        FiatAmount::Range(min, max) => format!("{} - {}", fiat(min, t), fiat(max, t)),
    };
    let flag = flag(&offer.fiat_code)
        .map(|f| format!(" {f}"))
        .unwrap_or_default();
    let amount = format!("{amount} {}{flag}", offer.fiat_code);
    lines.push(fill(t.for_amount, &[("amount", &amount)]));

    if !offer.payment_methods.is_empty() {
        // On a sell order the maker is the one receiving the fiat.
        let methods = offer.payment_methods.join(", ");
        lines.push(fill(
            if sell { t.receive_by } else { t.pay_by },
            &[("methods", &methods)],
        ));
    }

    if let Some(rating) = &offer.rating {
        lines.push(fill(t.trades, &[("n", &rating.reviews.to_string())]));
        match rating.days {
            0 => {}
            1 => lines.push(t.age_one.to_string()),
            days => lines.push(fill(t.age_many, &[("n", &days.to_string())])),
        }
    }

    let side = if sell { "SELL" } else { "BUY" };
    lines.push(format!("#{side}{}", offer.fiat_code));

    lines.push(price(offer, t));

    if let Some(stars) = offer.rating.as_ref().and_then(stars) {
        lines.push(stars);
    }

    lines.push(format!(":{}:", offer.order_id));

    lines.join("\n")
}

pub fn button(offer: &Offer, lang: Lang) -> &'static str {
    match offer.kind {
        OrderKind::Sell => lang.post().btn_buy,
        OrderKind::Buy => lang.post().btn_sell,
    }
}

/// "Precio: …" for a fixed order (sats set, no premium), "Tasa: …" for a market one.
///
/// lnp2pBot named its price source after "Tasa:". The event does not say which one the node
/// uses, so it says "mercado" instead of guessing.
fn price(offer: &Offer, t: &Post) -> String {
    if offer.sats > 0
        && offer.premium == 0.0
        && let FiatAmount::Fixed(a) = &offer.fiat_amount
        && let Ok(fiat) = a.parse::<f64>()
    {
        let per_btc = fiat / offer.sats as f64 * 100_000_000.0;
        if per_btc.is_finite() && per_btc > 0.0 {
            return format!("{}: {}", t.price, thousands(per_btc.round() as u64, t));
        }
    }
    if offer.premium > 0.0 {
        format!("{} +{}%", t.rate_market, decimal(offer.premium, t))
    } else if offer.premium < 0.0 {
        format!("{} -{}%", t.rate_market, decimal(-offer.premium, t))
    } else {
        t.rate_market.to_string()
    }
}

/// "4.8 ⭐⭐⭐⭐⭐ (35)", as lnp2pBot's `getStars`. Nothing for a maker without reviews.
fn stars(r: &Rating) -> Option<String> {
    if r.reviews == 0 {
        return None;
    }
    let average = format!("{:.1}", r.average);
    let average = average.strip_suffix(".0").unwrap_or(&average);
    let stars = "⭐".repeat(r.average.round().clamp(0.0, 5.0) as usize);
    Some(format!("{average} {stars} ({})", r.reviews))
}

/// Flag for an ISO 4217 code: its first two letters are the ISO 3166 country (EUR → EU,
/// which also has a flag). `X..` codes are supranational or metals and have none.
fn flag(code: &str) -> Option<String> {
    let bytes = code.as_bytes();
    if bytes.len() != 3 || !bytes.iter().all(u8::is_ascii_uppercase) || bytes[0] == b'X' {
        return None;
    }
    bytes[..2]
        .iter()
        .map(|b| char::from_u32(0x1F1E6 + u32::from(b - b'A')))
        .collect()
}

/// 1234567 → "1.234.567" in Spanish, "1,234,567" in English.
fn thousands(n: u64, t: &Post) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(t.thousands);
        }
        out.push(c);
    }
    out
}

/// 2 → "2", 1.5 → "1,5" in Spanish.
fn decimal(n: f64, t: &Post) -> String {
    let s = format!("{:.2}", n);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', &t.decimal.to_string())
}

/// Fiat amount as the event carries it, with the language's separators. Left untouched if
/// it is not a number, so nothing is invented in a public message.
fn fiat(raw: &str, t: &Post) -> String {
    match raw.parse::<f64>() {
        Ok(n) if (0.0..1e15).contains(&n) => {
            // Rounded to cents first, so 0.999 becomes "1" and not "0,1".
            let fixed = format!("{n:.2}");
            let (whole, cents) = fixed.split_once('.').unwrap_or((&fixed, ""));
            let whole = thousands(whole.parse().unwrap_or(0), t);
            match cents.trim_end_matches('0') {
                "" => whole,
                cents => format!("{whole}{}{cents}", t.decimal),
            }
        }
        _ => raw.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offer::tests::{NODE, tags};

    fn offer(pairs: &[&[&str]]) -> Offer {
        Offer::from_tags(&tags(pairs), 1, NODE).unwrap()
    }

    fn market_sell() -> Offer {
        let rating = r#"["rating",{"total_reviews":35,"total_rating":4.8,"days":300}]"#;
        offer(&[
            &["d", "abc"],
            &["k", "sell"],
            &["s", "pending"],
            &["f", "EUR"],
            &["amt", "0"],
            &["fa", "50", "200"],
            &["pm", "Bizum", "SEPA"],
            &["premium", "2"],
            &["rating", rating],
        ])
    }

    #[test]
    fn market_range_sell_order_in_spanish() {
        let o = market_sell();
        assert_eq!(
            message(&o, "Kmbalache", Lang::Es),
            "⚡️🍊⚡️🧌 Kmbalache\n\
             Vendiendo sats\n\
             Por 50 - 200 EUR 🇪🇺\n\
             Recibo pago por Bizum, SEPA\n\
             Tiene 35 operaciones exitosas\n\
             Usa Mostro hace 300 días\n\
             #SELLEUR\n\
             Tasa: mercado +2%\n\
             4.8 ⭐⭐⭐⭐⭐ (35)\n\
             :abc:"
        );
        assert_eq!(button(&o, Lang::Es), "Comprar satoshis");
    }

    #[test]
    fn market_range_sell_order_in_english() {
        let o = market_sell();
        assert_eq!(
            message(&o, "Kmbalache", Lang::En),
            "⚡️🍊⚡️🧌 Kmbalache\n\
             Selling sats\n\
             For 50 - 200 EUR 🇪🇺\n\
             Receive payment by Bizum, SEPA\n\
             Has 35 successful trades\n\
             Has been using Mostro for 300 days\n\
             #SELLEUR\n\
             Rate: market +2%\n\
             4.8 ⭐⭐⭐⭐⭐ (35)\n\
             :abc:"
        );
        assert_eq!(button(&o, Lang::En), "Buy satoshis");
    }

    #[test]
    fn fixed_buy_order_without_rating() {
        let o = offer(&[
            &["d", "abc"],
            &["k", "buy"],
            &["s", "pending"],
            &["f", "ARS"],
            &["amt", "100000"],
            &["fa", "92300"],
            &["pm", "MercadoPago"],
            &["premium", "0"],
        ]);
        assert_eq!(
            message(&o, "N", Lang::Es),
            "⚡️🍊⚡️🧌 N\n\
             Comprando 100.000 sats\n\
             Por 92.300 ARS 🇦🇷\n\
             Pago por MercadoPago\n\
             #BUYARS\n\
             Precio: 92.300.000\n\
             :abc:"
        );
        assert!(message(&o, "N", Lang::En).contains("Price: 92,300,000"));
        assert_eq!(button(&o, Lang::Es), "Vender satoshis");
    }

    #[test]
    fn helpers() {
        let es = Lang::Es.post();
        let en = Lang::En.post();
        assert_eq!(thousands(0, es), "0");
        assert_eq!(thousands(999, es), "999");
        assert_eq!(thousands(1_234_567, es), "1.234.567");
        assert_eq!(thousands(1_234_567, en), "1,234,567");
        assert_eq!(fiat("1500.5", es), "1.500,5");
        assert_eq!(fiat("1500.5", en), "1,500.5");
        assert_eq!(fiat("abc", es), "abc");
        assert_eq!(fiat("0.999", es), "1");
        assert_eq!(decimal(1.5, es), "1,5");
        assert_eq!(decimal(3.0, es), "3");
        assert_eq!(flag("USD").as_deref(), Some("🇺🇸"));
        assert_eq!(flag("XAF"), None);
        let r = |average, reviews| Rating {
            average,
            reviews,
            days: 0,
        };
        assert_eq!(stars(&r(5.0, 3)).as_deref(), Some("5 ⭐⭐⭐⭐⭐ (3)"));
        assert_eq!(stars(&r(3.44, 9)).as_deref(), Some("3.4 ⭐⭐⭐ (9)"));
        assert_eq!(stars(&r(0.0, 0)), None);
    }

    #[test]
    fn negative_premium() {
        let o = offer(&[
            &["d", "a"],
            &["k", "sell"],
            &["f", "EUR"],
            &["fa", "10"],
            &["premium", "-1.5"],
        ]);
        assert!(message(&o, "N", Lang::Es).contains("Tasa: mercado -1,5%"));
    }
}
