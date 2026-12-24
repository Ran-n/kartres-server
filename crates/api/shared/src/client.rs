/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.640209
+ Revised: 	2026/12/24 12:40:13.953144
*/

//! The client's address, for the rate limits. The Cloudflare tunnel calls from this computer, so
//! `CF-Connecting-IP` is trusted from a loopback peer only; any other peer is named by its socket.

use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;

const HEADER: &str = "cf-connecting-ip";

/// Whom the limits count: an IPv4 address, or the /64 network of an IPv6 one, because a single
/// subscriber holds all of a /64 and could otherwise use a new address for every attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClientAddress(pub IpAddr);

impl<S: Send + Sync> FromRequestParts<S> for ClientAddress {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|info| info.0.ip().to_canonical());
        let address = match peer {
            Some(peer) if peer.is_loopback() => named(parts).unwrap_or(peer),
            Some(peer) => peer,
            None => Ipv4Addr::UNSPECIFIED.into(),
        };
        Ok(Self(counted(address)))
    }
}

/// The address the tunnel says it is calling for.
fn named(parts: &Parts) -> Option<IpAddr> {
    let value = parts.headers.get(HEADER)?.to_str().ok()?;
    value.trim().parse().ok()
}

/// `address` as the limits count it; an IPv4 address written as IPv6 is the same IPv4 address.
fn counted(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => {
            let [a, b, c, d, ..] = address.segments();
            Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0).into()
        }
        address => address,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;

    /// Whom a call from `peer` with `header` counts as.
    async fn address(peer: Option<&str>, header: &str) -> String {
        let mut request = Request::builder().header(HEADER, header).body(()).unwrap();
        if let Some(peer) = peer {
            let socket = SocketAddr::new(peer.parse().unwrap(), 5000);
            request.extensions_mut().insert(ConnectInfo(socket));
        }
        let (mut parts, ()) = request.into_parts();
        let found = ClientAddress::from_request_parts(&mut parts, &()).await;
        found.unwrap().0.to_string()
    }

    #[tokio::test]
    async fn unit_the_tunnel_header_names_the_client() {
        for tunnel in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
            assert_eq!(address(Some(tunnel), "203.0.113.7").await, "203.0.113.7");
        }
    }

    #[tokio::test]
    async fn unit_without_a_readable_header_the_socket_names_it() {
        assert_eq!(address(Some("127.0.0.1"), "nonsense").await, "127.0.0.1");
    }

    #[tokio::test]
    async fn unit_a_header_from_another_computer_is_not_believed() {
        let direct = address(Some("198.51.100.2"), "203.0.113.7").await;
        assert_eq!(direct, "198.51.100.2");
        assert_eq!(address(None, "203.0.113.7").await, "0.0.0.0");
    }

    #[tokio::test]
    async fn unit_an_ipv6_address_counts_as_its_64_network() {
        let tunnel = Some("127.0.0.1");
        let first = address(tunnel, "2001:db8:1:2::1").await;
        assert_eq!(first, "2001:db8:1:2::");
        assert_eq!(address(tunnel, "2001:db8:1:2:ffff::9").await, first);
        assert_ne!(address(tunnel, "2001:db8:1:3::1").await, first);
        let direct = address(Some("2001:db8:1:2::7"), "203.0.113.7").await;
        assert_eq!(direct, first);
    }

    #[tokio::test]
    async fn unit_an_ipv4_address_written_as_ipv6_is_the_same_address() {
        let mapped = address(Some("127.0.0.1"), "::ffff:203.0.113.7").await;
        assert_eq!(mapped, "203.0.113.7");
    }
}
