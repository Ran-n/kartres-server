/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:50.640209
+ Revised: 	2026/12/23 15:19:50.640209
*/

//! The client's address, for the rate limits. The service listens on loopback only, behind the
//! Cloudflare tunnel, so `CF-Connecting-IP` is trusted; without it the socket's address is used.

use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;

const HEADER: &str = "cf-connecting-ip";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClientAddress(pub IpAddr);

impl<S: Send + Sync> FromRequestParts<S> for ClientAddress {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let header = parts
            .headers
            .get(HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|text| text.trim().parse().ok());
        let socket = || {
            parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|info| info.0.ip())
        };
        Ok(Self(
            header
                .or_else(socket)
                .unwrap_or(Ipv4Addr::UNSPECIFIED.into()),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;

    async fn address(request: Request<()>) -> IpAddr {
        let (mut parts, ()) = request.into_parts();
        ClientAddress::from_request_parts(&mut parts, &())
            .await
            .unwrap()
            .0
    }

    #[tokio::test]
    async fn unit_the_tunnel_header_names_the_client() {
        let request = Request::builder()
            .header(HEADER, "203.0.113.7")
            .body(())
            .unwrap();
        assert_eq!(
            address(request).await,
            "203.0.113.7".parse::<IpAddr>().unwrap()
        );
    }

    #[tokio::test]
    async fn unit_without_the_header_the_socket_names_it() {
        let mut request = Request::builder()
            .header(HEADER, "nonsense")
            .body(())
            .unwrap();
        let socket: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(socket));
        assert_eq!(address(request).await, socket.ip());
    }
}
