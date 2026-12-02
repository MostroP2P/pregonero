//! Channel message for an order, in plain text, line for line as lnp2pBot published them
//! (its `buildDescription` and `publishSellOrderMessage`), in the channel's language.
//!
//! The text speaks as the maker ("Vendiendo sats") and the button as the taker ("Comprar
//! satoshis"). Plain text means nothing coming from the event has to be escaped.
//!
//! Plain text is still turned into links by Telegram: a URL, a bare domain, an `@name` or
//! an email written by the maker (in the payment methods, say) becomes clickable in the
//! channel. Each channel chooses what happens to them ([`Links`]). Shown as text, they go
//! inside code spans, which Telegram never turns into links. The order id always does: some
//! of its digit groups would otherwise be read as a phone number.
//!
//! "Tiene N operaciones exitosas" uses the number of reviews: Mostro publishes no count of
//! completed trades, and a review can only be left once a trade has finished. Rating is
//! optional, so the figure may fall short but never overstates.

use mostro_core::order::Kind as OrderKind;

use crate::i18n::{Lang, Post, fill};
use std::ops::Range;

use crate::offer::{FiatAmount, Offer, Rating};
use crate::store::Links;

const HEADER: &str = "⚡️🍊⚡️🧌";

/// A channel message: its text and the spans shown as code, as `(offset, length)` in
/// UTF-16 code units, which is how Telegram counts.
#[derive(Debug, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    pub code: Vec<(usize, usize)>,
}

/// `node` is the name shown next to the header, so readers always see which node the order
/// comes from. `links` says what to do with links in every text that comes from the event.
pub fn message(offer: &Offer, node: &str, lang: Lang, links: Links) -> Message {
    let t = lang.post();
    let sell = offer.kind == OrderKind::Sell;
    // Anything but `Allow` also keeps each text on one line, so a line break in it cannot
    // fake a line of the message.
    let clean = |text: &str| match links {
        Links::Allow => text.to_string(),
        Links::Text => text.split_whitespace().collect::<Vec<_>>().join(" "),
        Links::Hide => without_links(text, t.link_hidden),
    };
    let fiat = |raw: &str| clean(&fiat(raw, t));
    let fiat_code = clean(&offer.fiat_code);
    let mut lines = vec![format!("{HEADER} {}", clean(node)).trim_end().to_string()];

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
        FiatAmount::Fixed(a) => fiat(a),
        FiatAmount::Range(min, max) => format!("{} - {}", fiat(min), fiat(max)),
    };
    let flag = flag(&fiat_code)
        .map(|f| format!(" {f}"))
        .unwrap_or_default();
    let amount = format!("{amount} {fiat_code}{flag}");
    lines.push(fill(t.for_amount, &[("amount", &amount)]));

    let methods: Vec<String> = offer
        .payment_methods
        .iter()
        .map(|m| clean(m))
        .filter(|m| !m.is_empty())
        .collect();
    if !methods.is_empty() {
        // On a sell order the maker is the one receiving the fiat.
        let methods = methods.join(", ");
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
    lines.push(format!("#{side}{fiat_code}"));

    lines.push(price(offer, t));

    if let Some(stars) = offer.rating.as_ref().and_then(stars) {
        lines.push(stars);
    }

    lines.push(format!(":{}:", offer.order_id));

    let text = lines.join("\n");
    // The id sits between the final colons.
    let id_start = text.len() - 1 - offer.order_id.len();
    let mut code: Vec<Range<usize>> = match links {
        Links::Text => link_ranges(&text[..id_start]),
        Links::Allow | Links::Hide => Vec::new(),
    };
    code.push(id_start..text.len() - 1);
    let code = code
        .into_iter()
        .filter(|r| !r.is_empty())
        .map(|r| {
            (
                text[..r.start].encode_utf16().count(),
                text[r].encode_utf16().count(),
            )
        })
        .collect();
    Message { text, code }
}

pub fn button(offer: &Offer, lang: Lang) -> &'static str {
    match offer.kind {
        OrderKind::Sell => lang.post().btn_buy,
        OrderKind::Buy => lang.post().btn_sell,
    }
}

/// `text` with each run of words Telegram would turn into a link replaced by `note`.
fn without_links(text: &str, note: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for word in text.split_whitespace() {
        if link_in(word).is_none() {
            out.push(word);
        } else if out.last() != Some(&note) {
            out.push(note);
        }
    }
    out.join(" ")
}

/// Byte ranges of the links in `text`.
fn link_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                if let Some(r) = link_in(&text[s..i]) {
                    out.push(s + r.start..s + r.end);
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// Where the link is inside `word`, without the punctuation around it, if the word is a
/// URL, a bare domain (`t.me/x`, `example.com`), an `@name` or an email. It errs on the
/// side of catching too much: a payment method like "Banco.Nacion" counts too.
fn link_in(word: &str) -> Option<Range<usize>> {
    let keep = |c: char| c.is_alphanumeric() || matches!(c, '@' | '/' | '-' | '_');
    let start = word.find(keep)?;
    let end = word
        .char_indices()
        .rev()
        .find(|&(_, c)| keep(c))
        .map(|(i, c)| i + c.len_utf8())?;
    let core = &word[start..end];
    let lower = core.to_lowercase();

    let is_link = lower.contains("://")
        || lower.starts_with("www.")
        || lower.starts_with("tg:")
        || core
            .split_once('@')
            .is_some_and(|(_, after)| after.chars().any(char::is_alphanumeric))
        || {
            let host = lower.split(['/', '?', '#', ':']).next().unwrap_or("");
            let labels: Vec<&str> = host.split('.').collect();
            let tld = labels.last().copied().unwrap_or("");
            labels.len() >= 2
                && labels
                    .iter()
                    .all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'))
                && tld.chars().count() >= 2
                && tld.chars().all(char::is_alphabetic)
        };
    is_link.then_some(start..end)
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
            message(&o, "Kmbalache", Lang::Es, Links::Text).text,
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
            message(&o, "Kmbalache", Lang::En, Links::Text).text,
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
    fn market_range_sell_order_in_portuguese() {
        let o = market_sell();
        assert_eq!(
            message(&o, "Kmbalache", Lang::Pt, Links::Text).text,
            "⚡️🍊⚡️🧌 Kmbalache\n\
             Vendendo sats\n\
             Por 50 - 200 EUR 🇪🇺\n\
             Receber pagamento por Bizum, SEPA\n\
             Tem 35 negociações de sucesso\n\
             Usa o Mostro há 300 dias\n\
             #SELLEUR\n\
             Taxa: mercado +2%\n\
             4.8 ⭐⭐⭐⭐⭐ (35)\n\
             :abc:"
        );
        assert_eq!(button(&o, Lang::Pt), "Compre satoshis");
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
            message(&o, "N", Lang::Es, Links::Text).text,
            "⚡️🍊⚡️🧌 N\n\
             Comprando 100.000 sats\n\
             Por 92.300 ARS 🇦🇷\n\
             Pago por MercadoPago\n\
             #BUYARS\n\
             Precio: 92.300.000\n\
             :abc:"
        );
        assert!(
            message(&o, "N", Lang::En, Links::Text)
                .text
                .contains("Price: 92,300,000")
        );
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

    fn with_links() -> Offer {
        offer(&[
            &["d", "abc"],
            &["k", "sell"],
            &["f", "EUR"],
            &["fa", "50"],
            &[
                "pm",
                "Bizum",
                "Pay at https://evil.example/x",
                "t.me/scam",
                "SEPA\nFake line",
            ],
            &[
                "pm",
                "write to @support_bot",
                "me@mail.example",
                "(evil.com)",
            ],
        ])
    }

    /// The texts of `m`'s code spans.
    fn code_of(m: &Message) -> Vec<String> {
        let units: Vec<u16> = m.text.encode_utf16().collect();
        m.code
            .iter()
            .map(|&(o, l)| String::from_utf16(&units[o..o + l]).unwrap())
            .collect()
    }

    #[test]
    fn links_as_text_are_code() {
        let m = message(&with_links(), "N", Lang::Es, Links::Text);
        assert!(
            m.text.contains(
                "Recibo pago por Bizum, Pay at https://evil.example/x, t.me/scam, SEPA Fake line, \
                 write to @support_bot, me@mail.example, (evil.com)\n"
            ),
            "{}",
            m.text
        );
        assert_eq!(
            code_of(&m),
            [
                "https://evil.example/x",
                "t.me/scam",
                "@support_bot",
                "me@mail.example",
                "evil.com",
                "abc"
            ]
        );
    }

    #[test]
    fn hidden_links_point_to_the_app() {
        let m = message(&with_links(), "N", Lang::Es, Links::Hide);
        assert!(
            m.text.contains(
                "Recibo pago por Bizum, Pay at (🔗 ver en la app), (🔗 ver en la app), \
                 SEPA Fake line, write to (🔗 ver en la app), (🔗 ver en la app), \
                 (🔗 ver en la app)\n"
            ),
            "{}",
            m.text
        );
        assert_eq!(code_of(&m), ["abc"]);
    }

    #[test]
    fn allowed_links_stay() {
        let m = message(&with_links(), "N", Lang::Es, Links::Allow);
        assert!(
            m.text.contains("https://evil.example/x, t.me/scam"),
            "{}",
            m.text
        );
        assert!(m.text.contains("SEPA\nFake line"), "{}", m.text);
        assert_eq!(code_of(&m), ["abc"]);
    }

    #[test]
    fn the_id_is_always_code() {
        // An emoji before it counts twice in UTF-16.
        let o = offer(&[
            &["d", "76a13eee-8392-4505-ab42-745ec0c5eb6f"],
            &["k", "buy"],
            &["f", "USD"],
            &["fa", "1"],
        ]);
        let m = message(&o, "Kmbalache 🇨🇺", Lang::Es, Links::Text);
        assert_eq!(code_of(&m), ["76a13eee-8392-4505-ab42-745ec0c5eb6f"]);
    }

    #[test]
    fn what_is_a_link() {
        for link in [
            "https://a.example",
            "HTTP://A.EXAMPLE",
            "www.example.com",
            "example.com",
            "t.me/x",
            "@name",
            "a@b.example",
            "tg://resolve?domain=x",
            "пример.рф",
            "evil.com,",
        ] {
            assert!(link_in(link).is_some(), "{link}");
        }
        for word in [
            "Bizum",
            "4.8",
            "1.234.567",
            "S.A.",
            "U.S.A",
            "@",
            "+2%",
            "#SELLEUR",
            "50",
        ] {
            assert!(link_in(word).is_none(), "{word}");
        }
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
        assert!(
            message(&o, "N", Lang::Es, Links::Text)
                .text
                .contains("Tasa: mercado -1,5%")
        );
    }
}
