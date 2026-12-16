//! Server-side downloads (ARCHITECTURE §9): URL vetting here, the yt-dlp wrapper in
//! `ytdlp`, the persistent job scheduler in `worker`.

pub mod worker;
pub mod ytdlp;

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use url::{Host, Url};

const MAX_URL_LEN: usize = 4096;
const DNS_TIMEOUT: Duration = Duration::from_secs(5);

pub const PRIVATE_REFUSED: &str = "Links to local or private network addresses are not allowed.";

fn forbidden_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation() // 192.0.2.0/24, 198.51.100.0/24, 203.0.113.0/24
        || a == 0 // "this network"
        || (a == 100 && (64..128).contains(&b)) // carrier-grade NAT, 100.64.0.0/10
        || (a == 192 && b == 0 && c == 0) // IETF protocol assignments, 192.0.0.0/24
        || (a == 192 && b == 88 && c == 99) // 6to4 relay anycast, 192.88.99.0/24
        || (a == 198 && (b & 0xfe) == 18) // benchmarking, 198.18.0.0/15
        || a >= 240 // reserved, 240.0.0.0/4
}

/// The IPv4 address in the last 32 bits.
fn low_v4(ip: Ipv6Addr) -> Ipv4Addr {
    let o = ip.octets();
    Ipv4Addr::new(o[12], o[13], o[14], o[15])
}

fn forbidden_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return forbidden_v4(v4);
    }
    let s = ip.segments();
    // Prefixes that carry an IPv4 address: judged by that address.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        // NAT64 well-known prefix, 64:ff9b::/96 (DNS64 maps public hosts here too).
        return forbidden_v4(low_v4(ip));
    }
    if s[0] == 0x2002 {
        // 6to4, 2002::/16: the IPv4 address follows the prefix.
        let v4 = Ipv4Addr::new((s[1] >> 8) as u8, s[1] as u8, (s[2] >> 8) as u8, s[2] as u8);
        return forbidden_v4(v4);
    }
    if s[0] == 0x2001 && s[1] == 0 {
        // Teredo, 2001::/32: the client's IPv4 address is stored inverted.
        let o = (!u32::from(low_v4(ip))).to_be_bytes();
        return forbidden_v4(Ipv4Addr::from(o));
    }
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || s[..6] == [0; 6] // IPv4-compatible (deprecated), ::/96
        || s[..3] == [0x64, 0xff9b, 1] // local-use NAT64, 64:ff9b:1::/48
        || s[..4] == [0x100, 0, 0, 0] // discard-only, 100::/64
        || (s[0] == 0x2001 && s[1] == 0xdb8) // documentation, 2001:db8::/32
        || (s[0] & 0xfe00) == 0xfc00 // unique local, fc00::/7
        || (s[0] & 0xffc0) == 0xfe80 // link-local, fe80::/10
        || (s[0] & 0xffc0) == 0xfec0 // site-local (deprecated), fec0::/10
}

/// Loopback, private, link-local, unspecified and similar non-public addresses.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => forbidden_v4(v4),
        IpAddr::V6(v6) => forbidden_v6(v6),
    }
}

/// Validates a download link: http(s), no credentials, and (unless allowed) a host that
/// resolves only to public addresses. The error is safe to show to users.
pub async fn check_url(raw: &str, allow_private: bool) -> Result<Url, &'static str> {
    let raw = raw.trim();
    if raw.len() > MAX_URL_LEN {
        return Err("That link is too long.");
    }
    let url = Url::parse(raw).map_err(|_| "That is not a valid link.")?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https links are supported.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Links with credentials are not supported.");
    }
    let host = url.host().ok_or("That is not a valid link.")?;
    if allow_private {
        return Ok(url);
    }
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<IpAddr> = match host {
        Host::Ipv4(ip) => vec![IpAddr::V4(ip)],
        Host::Ipv6(ip) => vec![IpAddr::V6(ip)],
        Host::Domain(d) => {
            let lookup = tokio::net::lookup_host((d, port));
            match tokio::time::timeout(DNS_TIMEOUT, lookup).await {
                Ok(Ok(it)) => it.map(|sa| sa.ip()).collect(),
                _ => return Err("The link's host could not be found."),
            }
        }
    };
    if addrs.is_empty() {
        return Err("The link's host could not be found.");
    }
    if addrs.into_iter().any(is_forbidden_ip) {
        return Err(PRIVATE_REFUSED);
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_addresses() {
        for s in [
            "127.0.0.1",
            "127.8.9.10",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "0.1.2.3",
            "100.64.0.1",
            "255.255.255.255",
            "224.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            // Added ranges.
            "192.0.0.1",
            "192.0.2.10",
            "198.51.100.1",
            "203.0.113.7",
            "198.18.0.1",
            "198.19.255.255",
            "240.0.0.1",
            "250.1.2.3",
            "192.88.99.1",
            "100.127.255.255",
            "fec0::1",
            "fdff:ffff::1",
            "febf::1",
            "ff0e::1",
            "2001:db8::1",
            "100::1",
            "::127.0.0.1",
            "::10.0.0.1",
            "::8.8.8.8",
            "64:ff9b::7f00:1",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b::c0a8:101",
            "64:ff9b:1::8.8.8.8",
            "2002:7f00:1::",
            "2002:a00:1::1",
            "2002:c0a8:101::1",
            "2001:0:4136:e378:8000:63bf:80ff:fffe", // Teredo client 127.0.0.1
        ] {
            assert!(is_forbidden_ip(ip(s)), "{s}");
        }
        for s in [
            "8.8.8.8",
            "1.1.1.1",
            "172.32.0.1",
            "100.128.0.1",
            "93.184.216.34",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
            "198.17.255.255",
            "198.20.0.1",
            "223.255.255.255",
            "100.63.255.255",
            "64:ff9b::808:808",
            "2002:808:808::1",
            "2001:0:4136:e378:8000:63bf:f7f7:f7f7", // Teredo client 8.8.8.8
            "2001:db9::1",
        ] {
            assert!(!is_forbidden_ip(ip(s)), "{s}");
        }
    }

    #[tokio::test]
    async fn url_checks() {
        assert!(check_url("ftp://example.com/x", true).await.is_err());
        assert!(check_url("not a url", true).await.is_err());
        assert!(check_url("https://u:p@example.com/", true).await.is_err());
        assert!(check_url("http://127.0.0.1/x", true).await.is_ok());
        assert_eq!(
            check_url("http://127.0.0.1/x", false).await.unwrap_err(),
            PRIVATE_REFUSED
        );
        assert_eq!(
            check_url("http://[::1]:8080/x", false).await.unwrap_err(),
            PRIVATE_REFUSED
        );
        assert_eq!(
            check_url("http://localhost/x", false).await.unwrap_err(),
            PRIVATE_REFUSED
        );
        assert!(check_url("https://8.8.8.8/v", false).await.is_ok());
    }
}
