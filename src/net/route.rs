//! The local side of the connection, read without sending anything.
//!
//! "Connecting" a UDP socket only asks the OS which interface and source address it would use to
//! reach a destination: no packet leaves the machine. When that answer changes, the route to the
//! internet changed (a VPN connected or dropped, Wi-Fi switched networks, a cable was plugged in),
//! so the public address may have changed too and is worth checking right away. While it stays the
//! same, the public IP can only change on the far side (the ISP), which polling with a long
//! interval catches. This needs no permissions and no platform-specific APIs.

use std::net::{IpAddr, SocketAddr, UdpSocket};

/// Where packets to the internet would leave from: the source address for IPv4 and for IPv6
/// (`None` for a family with no route, e.g. no IPv6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Route {
    pub v4: Option<IpAddr>,
    pub v6: Option<IpAddr>,
}

impl Route {
    /// No route to the internet at all: checking the public IP would only fail.
    pub fn offline(&self) -> bool {
        self.v4.is_none() && self.v6.is_none()
    }
}

// Public DNS resolvers as reference destinations; nothing is ever sent to them.
const V4_TARGET: &str = "1.1.1.1:53";
const V6_TARGET: &str = "[2606:4700:4700::1111]:53";

fn source_for(bind: &str, target: &str) -> Option<IpAddr> {
    let socket = UdpSocket::bind(bind).ok()?;
    socket.connect(target.parse::<SocketAddr>().ok()?).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

/// The current route. Takes microseconds and sends nothing.
pub fn current() -> Route {
    Route { v4: source_for("0.0.0.0:0", V4_TARGET), v6: source_for("[::]:0", V6_TARGET) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_the_route_never_fails_hard() {
        // Whatever this machine has (even nothing): it must answer, not panic.
        let r = current();
        if let Some(v4) = r.v4 {
            assert!(v4.is_ipv4());
        }
        assert!(Route::default().offline());
    }
}
