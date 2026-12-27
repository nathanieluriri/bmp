//! UDP datagram transport.
//!
//! BMP runs on plain UDP over the local Wi-Fi: one datagram is one protocol
//! message, no connection, no retransmission. Reliability comes from the design
//! instead — fixed 10 ms packets, sequence numbers, a jitter buffer that
//! tolerates reordering and loss, and keepalives that detect a dead peer.
//!
//! [`UdpLink`] is a thin async wrapper over [`tokio::net::UdpSocket`]; [`PeerKey`]
//! is what the hub keys its session table on.

use bmp_common::{BmpError, BmpResult, HEADER_LEN, MAX_PACKET_BYTES};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::UdpSocket;

/// A bound UDP socket shared between the receive loop and any sender.
#[derive(Clone)]
pub struct UdpLink {
    socket: Arc<UdpSocket>,
}

impl UdpLink {
    pub fn new(socket: UdpSocket) -> Self {
        Self {
            socket: Arc::new(socket),
        }
    }

    /// Bind for a hub (fixed port, so mDNS can advertise it) or a source (port 0).
    pub async fn bind(addr: SocketAddr) -> BmpResult<Self> {
        let socket = UdpSocket::bind(addr).await?;
        // Expedited forwarding: Wi-Fi maps it to the voice queue, which gets the
        // air ahead of downloads. A network that ignores it costs nothing.
        let _ = socket.set_tos_v4(0xB8);
        Ok(Self::new(socket))
    }

    /// Bind on every interface. `port` 0 asks the OS for an ephemeral port,
    /// which is what a source uses; a hub binds [`bmp_common::DEFAULT_PORT`].
    pub async fn bind_any(port: u16) -> BmpResult<Self> {
        Self::bind(SocketAddr::new(
            std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED),
            port,
        ))
        .await
    }

    pub fn local_addr(&self) -> BmpResult<SocketAddr> {
        self.socket.local_addr().map_err(BmpError::Io)
    }

    pub fn socket(&self) -> &Arc<UdpSocket> {
        &self.socket
    }

    /// Send one protocol message. Refuses anything that could not be a valid
    /// datagram, so a bug cannot turn into IP fragmentation noise on the network.
    pub async fn send(&self, packet: &[u8], target: SocketAddr) -> BmpResult<usize> {
        if packet.len() < HEADER_LEN {
            return Err(BmpError::Protocol("datagram shorter than the header"));
        }
        if packet.len() > crate::codec::MAX_DATAGRAM_BYTES {
            return Err(BmpError::Codec(format!(
                "datagram of {} bytes exceeds the {} byte ceiling",
                packet.len(),
                crate::codec::MAX_DATAGRAM_BYTES
            )));
        }
        Ok(self.socket.send_to(packet, target).await?)
    }

    /// Send the same datagram several times, spread out so one burst of
    /// interference cannot take every copy. The receiver drops the repeats.
    pub fn send_repeated(&self, packet: Vec<u8>, target: SocketAddr) {
        let _ = self.socket.try_send_to(&packet, target);
        let socket = self.socket.clone();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move {
                for gap in [15u64, 45, 140] {
                    tokio::time::sleep(std::time::Duration::from_millis(gap)).await;
                    let _ = socket.send_to(&packet, target).await;
                }
            });
        }
    }

    /// Receive one datagram into `buf`, returning the payload length and peer.
    pub async fn recv(&self, buf: &mut [u8]) -> BmpResult<(usize, SocketAddr)> {
        let (n, from) = self.socket.recv_from(buf).await?;
        if n < HEADER_LEN {
            return Err(BmpError::Protocol("short datagram"));
        }
        Ok((n, from))
    }

    /// Receive with a timeout, so a control loop can check its stop flag.
    pub async fn recv_timeout(
        &self,
        buf: &mut [u8],
        every: std::time::Duration,
    ) -> BmpResult<Option<(usize, SocketAddr)>> {
        match tokio::time::timeout(every, self.socket.recv_from(buf)).await {
            Ok(r) => {
                let (n, from) = r?;
                if n < HEADER_LEN {
                    return Err(BmpError::Protocol("short datagram"));
                }
                Ok(Some((n, from)))
            }
            Err(_) => Ok(None),
        }
    }
}

/// Identifies whoever we are talking to. A UDP "peer" is (address, device id):
/// the address alone changes when a phone roams to another AP or DHCP renews,
/// and the device id alone does not tell us where to send.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct PeerKey {
    pub addr: SocketAddr,
    pub device_id: [u8; 8],
}

impl PeerKey {
    pub fn new(addr: SocketAddr, device_id: [u8; 8]) -> Self {
        Self { addr, device_id }
    }

    pub fn device_hex(&self) -> String {
        bmp_common::DeviceId(self.device_id).hex()
    }
}

/// Convenience: the biggest payload any codec may produce.
pub const fn max_payload() -> usize {
    MAX_PACKET_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;
    use bmp_common::{encode_header, Header, MsgKind};

    fn msg(kind: MsgKind, payload: &[u8]) -> Vec<u8> {
        let mut h = Header::new(kind, 0);
        h.payload_len = payload.len() as u16;
        let mut out = Vec::new();
        encode_header(&h, &mut out);
        out.extend_from_slice(payload);
        out
    }

    #[tokio::test]
    async fn a_datagram_round_trips_over_loopback() {
        let a = UdpLink::bind("127.0.0.1:0".parse().unwrap())
            .await
            .unwrap();
        let b = UdpLink::bind("127.0.0.1:0".parse().unwrap())
            .await
            .unwrap();
        let packet = msg(MsgKind::Keepalive, b"ping");
        a.send(&packet, b.local_addr().unwrap()).await.unwrap();
        let mut buf = [0u8; 4096];
        let (n, from) = b.recv(&mut buf).await.unwrap();
        assert_eq!(from, a.local_addr().unwrap());
        let h = bmp_common::decode_header(&buf[..n]).unwrap();
        assert_eq!(h.kind, MsgKind::Keepalive as u8);
        assert_eq!(&buf[HEADER_LEN..n], b"ping");
    }

    #[tokio::test]
    async fn an_oversized_datagram_is_refused_before_it_is_sent() {
        let a = UdpLink::bind("127.0.0.1:0".parse().unwrap())
            .await
            .unwrap();
        let big = vec![0u8; crate::codec::MAX_DATAGRAM_BYTES + 1];
        let e = a
            .send(&big, "127.0.0.1:9".parse().unwrap())
            .await
            .unwrap_err();
        assert!(matches!(e, BmpError::Codec(_)), "{e}");
    }

    #[tokio::test]
    async fn recv_timeout_returns_none_instead_of_blocking_forever() {
        let a = UdpLink::bind("127.0.0.1:0".parse().unwrap())
            .await
            .unwrap();
        let mut buf = [0u8; 64];
        let got = a
            .recv_timeout(&mut buf, std::time::Duration::from_millis(30))
            .await
            .unwrap();
        assert!(got.is_none());
    }
}
