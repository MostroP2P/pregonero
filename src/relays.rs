//! Which relays pregonero is willing to connect to.
//!
//! Anyone can link any node, and a node's relay list (NIP-65) is whatever its operator
//! signed. Without this filter a hostile node could list `ws://127.0.0.1:…` or an address
//! on the server's private network and have pregonero connect there for it. Only `wss://`
//! to public hosts is accepted.

use std::net::{Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

/// Seeded into the database on first start. From then on the database rules: see
/// `pregonero relays`.
pub const DEFAULT_RELAYS: &[&str] = &[
    "wss://relay.mostro.network",
    "wss://nos.lol",
    "wss://relay.damus.io",
];

/// The URL normalised (`wss://host[:port][/path]`, no trailing slash), or `None` if it is
/// not a public `wss://` relay.
pub fn public_wss(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    if url.scheme() != "wss" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let public = match url.host()? {
        Host::Domain(d) => public_domain(d),
        Host::Ipv4(ip) => public_v4(ip),
        Host::Ipv6(ip) => public_v6(ip),
    };
    public.then(|| url.as_str().trim_end_matches('/').to_string())
}

fn public_domain(d: &str) -> bool {
    let d = d.trim_end_matches('.').to_ascii_lowercase();
    // A bare name ("relay") resolves through the local search domain.
    d.contains('.')
        && ![
            "localhost",
            ".local",
            ".internal",
            ".lan",
            ".home.arpa",
            ".onion",
        ]
        .iter()
        .any(|bad| d == bad.trim_start_matches('.') || d.ends_with(bad))
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0
        // 100.64.0.0/10, carrier-grade NAT
        || (a == 100 && (64..128).contains(&b)))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let first = ip.segments()[0];
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // fc00::/7 unique local, fe80::/10 link local
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_public_wss() {
        assert_eq!(
            public_wss("wss://nos.lol/").as_deref(),
            Some("wss://nos.lol")
        );
        assert_eq!(
            public_wss(" wss://relay.example.com:4433/sub ").as_deref(),
            Some("wss://relay.example.com:4433/sub")
        );
        assert!(public_wss("wss://8.8.8.8").is_some());
    }

    #[test]
    fn rejects_everything_else() {
        for bad in [
            "ws://nos.lol",
            "https://nos.lol",
            "wss://localhost",
            "wss://relay",
            "wss://printer.local",
            "wss://db.internal",
            "wss://127.0.0.1:7777",
            "wss://10.0.0.5",
            "wss://192.168.1.2",
            "wss://172.16.0.1",
            "wss://169.254.169.254",
            "wss://100.64.0.1",
            "wss://0.0.0.0",
            "wss://[::1]",
            "wss://[fd00::1]",
            "wss://[fe80::1]",
            "wss://[::ffff:127.0.0.1]",
            "wss://user:pass@nos.lol",
            "not a url",
        ] {
            assert_eq!(public_wss(bad), None, "{bad}");
        }
    }
}
