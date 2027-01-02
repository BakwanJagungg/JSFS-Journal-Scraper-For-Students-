//! Keeps the crawler on the public internet: journal pages, their redirects and the names they
//! resolve to must never reach loopback, link-local, private or reserved addresses (SSRF).
//!
//! The check runs at three points, because each one alone can be bypassed:
//! the URL itself (IP literals skip DNS), every redirect hop, and the DNS answer that is
//! actually connected to (so a public name cannot point, or be rebound, to a private address).

use once_cell::sync::Lazy;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use url::{Host, Url};

/// Error code returned by the fetch layer when an address is refused.
pub const BLOCKED_ADDRESS: &str = "blocked_address";

/// Refusal raised by the guard; kept as a type so it can be found inside a `reqwest::Error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedAddress(pub String);

impl std::fmt::Display for BlockedAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Alamat {} diblokir karena mengarah ke jaringan lokal, privat, atau tercadang.",
            self.0
        )
    }
}

impl std::error::Error for BlockedAddress {}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let embedded = |hi: u16, lo: u16| {
        let ([a, b], [c, d]) = (hi.to_be_bytes(), lo.to_be_bytes());
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    match s {
        [0, 0, 0, 0, 0, 0xffff, hi, lo] => embedded(hi, lo),
        // NAT64: how IPv6-only networks reach IPv4 hosts.
        [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => embedded(hi, lo),
        // 6to4 carries an IPv4 address as well.
        [0x2002, hi, lo, ..] => embedded(hi, lo),
        // Teredo, ORCHID and documentation ranges.
        [0x2001, b, ..] if b < 0x200 || b == 0xdb8 => false,
        [0x3fff, b, ..] if b < 0x1000 => false,
        // Only 2000::/3 is handed out for public use; this drops ::1, fc00::/7, fe80::/10, ff00::/8.
        [a, ..] => a & 0xe000 == 0x2000,
    }
}

/// Whether `ip` is a public unicast address.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_local_name(domain: &str) -> bool {
    let name = domain.trim_end_matches('.').to_ascii_lowercase();
    ["localhost", "local", "internal", "lan", "home.arpa"]
        .iter()
        .any(|suffix| {
            name.strip_suffix(suffix)
                .is_some_and(|head| head.is_empty() || head.ends_with('.'))
        })
}

/// Hosts of the proxies set in the environment. `reqwest` resolves them with the same resolver,
/// and a campus proxy normally has a private address.
static PROXY_HOSTS: Lazy<Vec<String>> = Lazy::new(|| {
    ["http_proxy", "https_proxy", "all_proxy"]
        .iter()
        .flat_map(|key| [key.to_string(), key.to_ascii_uppercase()])
        .filter_map(|key| std::env::var(key).ok())
        .filter_map(|raw| proxy_host(&raw))
        .collect()
});

fn proxy_host(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let full = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("http://{raw}")
    };
    Some(Url::parse(&full).ok()?.host_str()?.to_ascii_lowercase())
}

/// Mock servers that the tests opened themselves; nothing else on loopback is reachable.
#[cfg(test)]
static TEST_SERVERS: Lazy<std::sync::Mutex<std::collections::HashSet<SocketAddr>>> =
    Lazy::new(Default::default);

#[cfg(test)]
pub fn allow_test_server(addr: SocketAddr) {
    TEST_SERVERS.lock().unwrap().insert(addr);
}

fn may_connect(addr: SocketAddr) -> bool {
    #[cfg(test)]
    if TEST_SERVERS.lock().unwrap().contains(&addr) {
        return true;
    }
    is_public_ip(addr.ip())
}

/// Refuse a URL whose scheme is not HTTP(S) or whose host is a local name or a non-public IP.
/// The URL parser already turns forms such as `http://0x7f.1/` into plain IPv4.
pub fn check_url(url: &Url) -> Result<(), BlockedAddress> {
    let blocked = || BlockedAddress(url.host_str().unwrap_or(url.scheme()).to_string());
    if !matches!(url.scheme(), "http" | "https") {
        return Err(blocked());
    }
    let port = url.port_or_known_default().unwrap_or(0);
    let allowed = match url.host() {
        Some(Host::Ipv4(ip)) => may_connect(SocketAddr::new(ip.into(), port)),
        Some(Host::Ipv6(ip)) => may_connect(SocketAddr::new(ip.into(), port)),
        Some(Host::Domain(name)) => {
            !is_local_name(name) && !PROXY_HOSTS.iter().any(|p| p.eq_ignore_ascii_case(name))
        }
        None => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(blocked())
    }
}

/// Resolve `host` and keep only public addresses; an answer without any is a refusal.
pub async fn resolve_public(host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
    let mut addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
    if addrs.is_empty() {
        return Ok(addrs);
    }
    addrs.retain(|addr| may_connect(*addr));
    if addrs.is_empty() {
        tracing::warn!("blocked non-public DNS answer for {host}");
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            BlockedAddress(host.to_string()),
        ));
    }
    Ok(addrs)
}

/// DNS resolver for the crawler clients: the system resolver, without non-public answers.
pub struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str();
            let addrs = if PROXY_HOSTS.iter().any(|p| p.eq_ignore_ascii_case(host)) {
                tokio::net::lookup_host((host, 0)).await?.collect()
            } else {
                resolve_public(host, 0).await?
            };
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// The default redirect limit, with every hop checked like the first URL.
pub fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| match check_url(attempt.url()) {
        Ok(()) => reqwest::redirect::Policy::default().redirect(attempt),
        Err(blocked) => {
            tracing::warn!("blocked redirect to {}", blocked.0);
            attempt.error(blocked)
        }
    })
}

/// Whether a request failed because the guard refused an address.
pub fn is_blocked_error(err: &(dyn std::error::Error + 'static)) -> bool {
    let mut cur = Some(err);
    while let Some(e) = cur {
        // An `io::Error` skips its own payload in `source()`, so look inside it.
        let inner = e
            .downcast_ref::<std::io::Error>()
            .and_then(|io| io.get_ref())
            .is_some_and(|payload| payload.is::<BlockedAddress>());
        if inner || e.is::<BlockedAddress>() {
            return true;
        }
        cur = e.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(url: &str) -> bool {
        check_url(&Url::parse(url).unwrap()).is_ok()
    }

    #[test]
    fn local_private_and_reserved_targets_are_refused() {
        for url in [
            "http://127.0.0.1/",
            "http://localhost/",
            "http://LOCALHOST.:8080/",
            "http://app.localhost/",
            "http://169.254.169.254/latest/meta-data/",
            "http://10.0.0.1/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://100.64.0.1/",
            "http://0.0.0.0/",
            "http://198.18.0.1/",
            "http://224.0.0.1/",
            "http://255.255.255.255/",
            // Other spellings of 127.0.0.1.
            "http://2130706433/",
            "http://0x7f.1/",
            "http://0177.0.0.1/",
            "http://[::1]/",
            "http://[::]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[64:ff9b::a00:1]/",
            "http://[2002:a00:1::1]/",
            "http://[fe80::1]/",
            "http://[fd00::1]/",
            "http://[2001:db8::1]/",
            "http://router.lan/",
            "http://metadata.google.internal/",
            "file:///C:/Windows/System32",
            "ftp://example.com/",
        ] {
            assert!(!allowed(url), "{url} must be refused");
        }
    }

    #[test]
    fn public_targets_stay_reachable() {
        for url in [
            "https://ejournal.kampus.ac.id/index.php/jsi?uji=1&tanda=2",
            "http://103.10.20.30:8080/index.php/jurnal",
            "http://172.32.0.1/",
            "http://100.128.0.1/",
            "https://[2606:4700:4700::1111]/",
            "https://[64:ff9b::808:808]/",
            "https://jurnal-local.ac.id/",
            "https://thelan.id/",
        ] {
            assert!(allowed(url), "{url} must stay reachable");
        }
    }

    #[test]
    fn proxy_host_is_read_from_common_forms() {
        assert_eq!(
            proxy_host("http://user:pw@Proxy.Kampus.ac.id:3128").as_deref(),
            Some("proxy.kampus.ac.id")
        );
        assert_eq!(
            proxy_host("proxy.kampus.ac.id:3128").as_deref(),
            Some("proxy.kampus.ac.id")
        );
        assert_eq!(proxy_host(""), None);
    }

    #[tokio::test]
    async fn name_that_resolves_to_loopback_is_refused() {
        let err = resolve_public("localhost", 80).await.unwrap_err();
        assert!(is_blocked_error(&err));
    }
}
