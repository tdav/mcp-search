use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::net::lookup_host;
use url::Url;

use crate::error::AppError;

/// Returns `true` only if the IP address is globally routable on the public internet.
/// Explicitly blocks loopback, RFC1918 private networks, link-local (including OCI IMDS
/// `169.254.169.254`), CGNAT (`100.64.0.0/10`), multicast, documentation, and IPv6 ULA/link-local.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64; // 100.64.0.0/10
    let is_benchmark = octets[0] == 198 && (octets[1] == 18 || octets[1] == 19); // 198.18.0.0/15
    let is_ietf_protocol = octets[0] == 192 && octets[1] == 0 && octets[2] == 0; // 192.0.0.0/24
    let is_reserved = octets[0] >= 240; // 240.0.0.0/4

    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || octets[0] == 0
        || is_cgnat
        || is_benchmark
        || is_ietf_protocol
        || is_reserved)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }

    let segments = ip.segments();
    let is_unique_local = (segments[0] & 0xfe00) == 0xfc00; // fc00::/7
    let is_unicast_link_local = (segments[0] & 0xffc0) == 0xfe80; // fe80::/10
    let is_documentation = segments[0] == 0x2001 && segments[1] == 0x0db8; // 2001:db8::/32

    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_unique_local
        || is_unicast_link_local
        || is_documentation)
}

/// Validates URL scheme, hostname, and resolved IP addresses against SSRF rules.
pub async fn validate_url_ssrf(raw_url: &str) -> Result<Url, AppError> {
    let url = Url::parse(raw_url.trim())
        .map_err(|e| AppError::InvalidInput(format!("invalid URL: {e}")))?;

    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(AppError::SsrfBlocked(format!(
                "scheme '{other}' is not allowed (only http/https)"
            )));
        }
    }

    let host = url
        .host_str()
        .ok_or_else(|| AppError::InvalidInput("URL has no host".into()))?;

    let host_lower = host.to_lowercase();
    if host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower.ends_with(".local")
        || host_lower.ends_with(".internal")
    {
        return Err(AppError::SsrfBlocked(format!(
            "host '{host}' is blocked by SSRF policy"
        )));
    }

    // If host is an IP literal, validate directly without DNS lookup
    let stripped = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = stripped.parse::<IpAddr>() {
        if !is_public_ip(ip) {
            return Err(AppError::SsrfBlocked(format!(
                "IP address '{ip}' is not publicly routable"
            )));
        }
        return Ok(url);
    }

    let port = url.port_or_known_default().unwrap_or(80);
    let addrs: Vec<SocketAddr> = lookup_host((host, port))
        .await
        .map_err(|e| AppError::PageFetch(format!("DNS resolution failed for '{host}': {e}")))?
        .collect();

    if addrs.is_empty() {
        return Err(AppError::PageFetch(format!(
            "DNS returned no addresses for '{host}'"
        )));
    }

    for addr in &addrs {
        if !is_public_ip(addr.ip()) {
            return Err(AppError::SsrfBlocked(format!(
                "host '{host}' resolved to non-public IP '{}'",
                addr.ip()
            )));
        }
    }

    Ok(url)
}

/// Custom `reqwest` DNS resolver that blocks DNS rebinding to private/metadata IPs at connect time.
#[derive(Debug, Default)]
pub struct SafeDnsResolver;

impl Resolve for SafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = lookup_host((host.as_str(), 0))
                .await?
                .filter(|addr| is_public_ip(addr.ip()))
                .collect();

            if addrs.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("all resolved IPs for '{host}' were blocked by SSRF policy"),
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }

            let iter: Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_oci_imds_and_private_ips() {
        assert!(!is_public_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_public_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("10.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("172.16.0.1".parse().unwrap()));
        assert!(!is_public_ip("192.168.1.1".parse().unwrap()));
        assert!(!is_public_ip("100.64.0.1".parse().unwrap()));
        assert!(!is_public_ip("::1".parse().unwrap()));
        assert!(!is_public_ip("fe80::1".parse().unwrap()));
        assert!(!is_public_ip("fc00::1".parse().unwrap()));
        assert!(!is_public_ip("::ffff:169.254.169.254".parse().unwrap()));
    }

    #[test]
    fn allows_public_ips() {
        assert!(is_public_ip("1.1.1.1".parse().unwrap()));
        assert!(is_public_ip("8.8.8.8".parse().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn blocks_local_and_file_urls() {
        assert!(validate_url_ssrf("file:///etc/passwd").await.is_err());
        assert!(
            validate_url_ssrf("http://127.0.0.1:8888/search")
                .await
                .is_err()
        );
        assert!(
            validate_url_ssrf("http://169.254.169.254/opc/v2/instance/")
                .await
                .is_err()
        );
        assert!(
            validate_url_ssrf("http://localhost:8080/healthz")
                .await
                .is_err()
        );
    }
}
