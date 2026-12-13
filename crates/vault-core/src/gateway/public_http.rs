use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    redirect::Policy,
    Client, ClientBuilder,
};
use std::{net::IpAddr, sync::Arc, time::Duration};
use url::{Host, Url};

// Filter the actual socket addresses used by reqwest, including after redirects.
// Checking a separate DNS lookup before connecting would allow DNS rebinding.
fn public_address(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !matches!(v4.octets(), [0 | 224..=255, ..] | [100, 64..=127, ..])
        }
        IpAddr::V6(v6) => (v6.segments()[0] & 0xe000) == 0x2000,
    }
}

struct PublicDns;
impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((name.as_str().to_owned(), 0)).await?;
            Ok(Box::new(addresses.filter(|a| public_address(a.ip()))) as Addrs)
        })
    }
}

pub(super) fn allowed(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && match url.host() {
            Some(Host::Ipv4(ip)) => public_address(ip.into()),
            Some(Host::Ipv6(ip)) => public_address(ip.into()),
            Some(Host::Domain(name)) => {
                let name = name.trim_end_matches('.');
                name.contains('.')
                    && name != "vault.substore.internal"
                    && !name.ends_with(".localhost")
                    && !name.ends_with(".local")
            }
            None => false,
        }
}

pub(super) fn source_client() -> ClientBuilder {
    // Never share the backend's TLS pin, credentials, cookies or URL restoration.
    Client::builder()
        .no_proxy()
        .dns_resolver(Arc::new(PublicDns))
        .referer(false)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .redirect(Policy::custom(|attempt| {
            let downgrade = attempt
                .previous()
                .last()
                .is_some_and(|prev| prev.scheme() == "https" && attempt.url().scheme() != "https");
            if attempt.previous().len() > 5 || downgrade || !allowed(attempt.url()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
}
