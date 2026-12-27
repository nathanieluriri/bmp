//! mDNS discovery: the hub announces `_bmp._udp.local.`, the phone browses it.
//!
//! A purpose-built subset of RFC 6762/1035 rather than a dependency, for two
//! reasons: the Windows and Android build targets both need it to compile with no
//! C code, and BMP only ever needs one service type, three record types and a
//! TXT payload. What is implemented:
//!
//! * PTR question for `_bmp._udp.local.` (browse).
//! * PTR answer + SRV (host/port) + TXT (`nm/vr/fp/pr/pt`) + A record (announce).
//! * Label compression on *read* — every real responder uses it — and simple
//!   uncompressed names on write.
//!
//! Anything else on the wire is ignored rather than treated as an error: 5353 is
//! a shared, chatty port.

use bmp_common::{BmpError, BmpResult, HubInfo, MDNS_SERVICE_TYPE, PROTOCOL_VERSION};
use std::net::{Ipv4Addr, SocketAddr};

/// All mDNS traffic goes to this group and port.
pub const MDNS_GROUP_V4: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
pub const MDNS_PORT: u16 = 5353;

const TYPE_A: u16 = 1;
const TYPE_TXT: u16 = 16;
const TYPE_SRV: u16 = 33;
const TYPE_PTR: u16 = 12;
const CLASS_IN: u16 = 1;
/// Bit 15 of the class field in a *response* means "cache-flush" (RFC 6762 10.2).
const CACHE_FLUSH: u16 = 1 << 15;

/// One parsed resource record. `rdata` is left raw; the helpers decode what they
/// care about.
///
/// `rdata_at` is the offset of the RDATA inside the original datagram, which is
/// needed to resolve a domain name embedded in it: compression pointers are
/// relative to the *message*, so the rdata slice on its own is not enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub rtype: u16,
    pub ttl: u32,
    pub rdata: Vec<u8>,
    pub rdata_at: usize,
}

/// A decoded mDNS message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    pub queries: Vec<String>,
    pub records: Vec<Record>,
    /// `true` for a response (the QR bit).
    pub response: bool,
    /// The datagram this was parsed from, for pointer resolution.
    pub raw: Vec<u8>,
}

impl Message {
    /// Read the domain name stored in a record's RDATA, `skip` bytes in, following
    /// any compression pointers against the whole message.
    pub fn name_in(&self, r: &Record, skip: usize) -> BmpResult<String> {
        read_name(&self.raw, &mut (r.rdata_at + skip))
    }
}

fn write_name(name: &str, out: &mut Vec<u8>) {
    for label in name.split('.') {
        if label.is_empty() {
            continue;
        }
        // DNS labels are 63 bytes; a device name from the UI could exceed that.
        let bytes: Vec<u8> = label.bytes().take(63).collect();
        out.push(bytes.len() as u8);
        out.extend_from_slice(&bytes);
    }
    out.push(0);
}

fn read_name(buf: &[u8], at: &mut usize) -> BmpResult<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut hops = 0usize;
    let mut cur = *at;
    // Where the name started, so the caller's cursor advances past the *first*
    // length byte and not past the compression target.
    let mut end = None;
    loop {
        if cur >= buf.len() {
            return Err(BmpError::Protocol("dns name runs past the message"));
        }
        let len = buf[cur];
        if len & 0xC0 == 0xC0 {
            // Compression pointer: two bytes, then continue reading there.
            if cur + 1 >= buf.len() {
                return Err(BmpError::Protocol("truncated compression pointer"));
            }
            end.get_or_insert(cur + 2);
            let ptr = (((len & 0x3F) as usize) << 8) | buf[cur + 1] as usize;
            if ptr >= buf.len() || hops > 8 {
                return Err(BmpError::Protocol("compression pointer loop"));
            }
            cur = ptr;
            hops += 1;
            continue;
        }
        cur += 1;
        if len == 0 {
            break;
        }
        if cur + len as usize > buf.len() {
            return Err(BmpError::Protocol("dns label runs past the message"));
        }
        parts.push(
            String::from_utf8_lossy(&buf[cur..cur + len as usize])
                .chars()
                .map(|c| if c == '.' { '\\' } else { c })
                .collect(),
        );
        cur += len as usize;
    }
    *at = end.unwrap_or(cur);
    if parts.is_empty() {
        Ok(String::from("."))
    } else {
        Ok(parts.join("."))
    }
}

fn write_u16(v: u16, out: &mut Vec<u8>) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn read_u16(buf: &[u8], at: &mut usize) -> BmpResult<u16> {
    if *at + 2 > buf.len() {
        return Err(BmpError::Protocol("short u16"));
    }
    let v = u16::from_be_bytes([buf[*at], buf[*at + 1]]);
    *at += 2;
    Ok(v)
}

/// A PTR question for the BMP service type.
pub fn build_query() -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    // 12 byte DNS header: id, flags, QDCOUNT, ANCOUNT, NSCOUNT, ARCOUNT.
    out.extend_from_slice(&[0u8; 4]); // id, flags = 0 (query)
    write_u16(1, &mut out); // QDCOUNT
    out.extend_from_slice(&[0u8; 6]); // ANCOUNT, NSCOUNT, ARCOUNT
    write_name(MDNS_SERVICE_TYPE, &mut out);
    write_u16(TYPE_PTR, &mut out);
    write_u16(CLASS_IN, &mut out);
    out
}

/// A full announcement: one PTR tying the instance to the service type, plus the
/// SRV/TXT/A records a browser needs to reach the hub without a second query.
pub fn build_announce(instance: &str, hub: &HubInfo, ip: Ipv4Addr) -> Vec<u8> {
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(&[0u8; 2]); // id: always 0 for multicast DNS
    write_u16(0x8400, &mut out); // flags: response, authoritative answer
    write_u16(0, &mut out); // QDCOUNT
    write_u16(4, &mut out); // ANCOUNT
    out.extend_from_slice(&[0u8; 4]); // NSCOUNT, ARCOUNT

    let service_name = dns_service_name();
    let full_instance = format!("{instance}.{service_name}");

    // 1. PTR: "this instance is an instance of that service type".
    record(&mut out, &service_name, TYPE_PTR, 120, |r| {
        write_name(&full_instance, r)
    });
    // 2. SRV: where to reach it.
    record(&mut out, &full_instance, TYPE_SRV, 120, |r| {
        write_u16(0, r); // priority
        write_u16(0, r); // weight
        write_u16(hub.port, r);
        // Target host: a name, but the browser mostly needs the port and the A
        // record below, so use a stable non-resolving placeholder label.
        write_name(&format!("bmp-{}", hub.fingerprint), r);
    });
    // 3. TXT: the human-readable part the phone shows in its list.
    record(&mut out, &full_instance, TYPE_TXT, 120, |r| {
        write_txt(&hub.text_pairs(), r)
    });
    // 4. A: so the phone does not need a second round trip for the address.
    record(&mut out, &format!("bmp-{}", hub.fingerprint), TYPE_A, 120, |r| {
        r.extend_from_slice(&ip.octets())
    });
    out
}

/// The TTL=0 goodbye that removes the record from other caches (spec: a hub that
/// is closed must vanish from the phone's list immediately, not after a timeout).
pub fn build_goodbye(instance: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(128);
    out.extend_from_slice(&[0u8; 2]);
    write_u16(0x8400, &mut out);
    write_u16(0, &mut out); // QDCOUNT
    write_u16(1, &mut out); // ANCOUNT: the PTR, with TTL 0
    out.extend_from_slice(&[0u8; 4]); // NSCOUNT, ARCOUNT
    let service_name = dns_service_name();
    record(&mut out, &service_name, TYPE_PTR, 0, |r| {
        write_name(&format!("{instance}.{service_name}"), r)
    });
    out
}

fn record(
    out: &mut Vec<u8>,
    name: &str,
    rtype: u16,
    ttl: u32,
    rdata: impl FnOnce(&mut Vec<u8>),
) {
    let mut data = Vec::with_capacity(32);
    rdata(&mut data);
    write_name(name, out);
    write_u16(rtype, out);
    write_u16(CLASS_IN | CACHE_FLUSH, out);
    out.extend_from_slice(&ttl.to_be_bytes());
    write_u16(data.len() as u16, out);
    out.extend_from_slice(&data);
}

fn write_txt(pairs: &[(String, String)], out: &mut Vec<u8>) {
    for (k, v) in pairs {
        // Each TXT item is length-prefixed and must stay under 255 bytes.
        let item = format!("{k}={v}");
        let bytes = item.as_bytes();
        let n = bytes.len().min(255);
        out.push(n as u8);
        out.extend_from_slice(&bytes[..n]);
    }
}

fn read_txt(mut data: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    while let Some((&len, rest)) = data.split_first() {
        let n = len as usize;
        if n > rest.len() {
            break;
        }
        let item = String::from_utf8_lossy(&rest[..n]).to_string();
        if let Some((k, v)) = item.split_once('=') {
            out.push((k.to_string(), v.to_string()));
        }
        data = &rest[n..];
    }
    out
}

/// The service type without the trailing `.local.` that mDNS appends on the wire
/// is not standard — we keep the fully qualified name everywhere.
fn dns_service_name() -> String {
    MDNS_SERVICE_TYPE.trim_end_matches('.').to_string()
}

/// Parse a query or response. Unparseable messages are returned as `Err`; the
/// callers treat that as "not BMP, ignore".
pub fn parse(buf: &[u8]) -> BmpResult<Message> {
    if buf.len() < 12 {
        return Err(BmpError::Protocol("dns header too short"));
    }
    let flags = u16::from_be_bytes([buf[2], buf[3]]);
    let qd = u16::from_be_bytes([buf[4], buf[5]]) as usize;
    let an = u16::from_be_bytes([buf[6], buf[7]]) as usize;
    let ns = u16::from_be_bytes([buf[8], buf[9]]) as usize;
    let ar = u16::from_be_bytes([buf[10], buf[11]]) as usize;
    let mut at = 12usize;
    let mut msg = Message {
        response: flags & 0x8000 != 0,
        raw: buf.to_vec(),
        ..Default::default()
    };
    for _ in 0..qd {
        let name = read_name(buf, &mut at)?;
        at += 4; // qtype + qclass
        if at > buf.len() {
            return Err(BmpError::Protocol("truncated question"));
        }
        msg.queries.push(name);
    }
    for _ in 0..an + ns + ar {
        let name = read_name(buf, &mut at)?;
        let rtype = read_u16(buf, &mut at)?;
        let rclass = read_u16(buf, &mut at)?;
        if at + 6 > buf.len() {
            return Err(BmpError::Protocol("truncated record"));
        }
        let ttl = u32::from_be_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
        at += 4;
        let len = read_u16(buf, &mut at)? as usize;
        if at + len > buf.len() {
            return Err(BmpError::Protocol("truncated rdata"));
        }
        // Only IN-class records are interesting; anything else is noise.
        if rclass & !CACHE_FLUSH == CLASS_IN {
            msg.records.push(Record {
                name,
                rtype,
                ttl,
                rdata: buf[at..at + len].to_vec(),
                rdata_at: at,
            });
        }
        at += len;
    }
    Ok(msg)
}

/// A hub found by browsing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredHub {
    /// The instance label, e.g. "Living Room PC".
    pub instance: String,
    pub name: String,
    pub version: String,
    pub fingerprint: String,
    pub protocol_version: u8,
    pub addr: SocketAddr,
    /// `false` when the record expired without a refresh.
    pub seen: bool,
}

/// Turn a parsed response into hub entries. Incomplete announcements are
/// dropped: a half-known hub is worse than no hub, because the user would pair
/// with something the phone cannot reach.
/// `src_ip` is the address the *datagram* came from. mDNS answers usually carry
/// an A record, but a responder that omits one is still reachable at its source
/// address, so that is the fallback rather than a reason to discard the hub.
pub fn hubs_from_message(msg: &Message, src_ip: Option<Ipv4Addr>) -> Vec<DiscoveredHub> {
    let mut out: Vec<DiscoveredHub> = Vec::new();
    let mut instance: Option<String> = None;
    let mut txt: Option<Vec<(String, String)>> = None;
    let mut port = None;
    let mut a_record = None;
    for r in &msg.records {
        match r.rtype {
            TYPE_PTR => {
                if r.name == dns_service_name() {
                    let target = msg.name_in(r, 0).unwrap_or_default();
                    instance = Some(
                        target
                            .strip_suffix(&format!(".{}", dns_service_name()))
                            .unwrap_or(&target)
                            .to_string(),
                    );
                }
            }
            TYPE_TXT => txt = Some(read_txt(&r.rdata)),
            TYPE_SRV => {
                // priority, weight, port, then a target name.
                if r.rdata.len() >= 6 {
                    port = Some(u16::from_be_bytes([r.rdata[4], r.rdata[5]]));
                }
            }
            TYPE_A if r.rdata.len() == 4 => {
                a_record = Some(Ipv4Addr::new(
                    r.rdata[0],
                    r.rdata[1],
                    r.rdata[2],
                    r.rdata[3],
                ))
            }
            _ => {}
        }
    }
    let (Some(instance), Some(txt), Some(port)) = (instance.clone(), txt, port) else {
        return out;
    };
    let Some(ip) = a_record.or(src_ip) else {
        return out;
    };
    let get = |k: &str| {
        txt.iter()
            .find(|(t, _)| t == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    out.push(DiscoveredHub {
        name: get("nm"),
        instance,
        version: get("vr"),
        fingerprint: get("fp"),
        protocol_version: get("pr").parse().unwrap_or(0),
        addr: SocketAddr::new(std::net::IpAddr::V4(ip), port),
        seen: true,
    });
    out
}

/// Build a std UDP socket configured for mDNS and hand it to tokio.
///
/// Reuse is set because 5353 is shared by every mDNS responder on the machine
/// (Avahi, Bonjour, and BMP). On Windows `SO_REUSEADDR` behaves like BSD
/// `SO_REUSEADDR`; the multicast join is what actually matters there.
pub fn bind_mdns_socket() -> BmpResult<tokio::net::UdpSocket> {
    bind_mdns_socket_on(None)
}

/// Same as [`bind_mdns_socket`], but joins the multicast group on a specific
/// interface address. A multi-homed machine (Wi-Fi plus VPN/vEthernet) otherwise
/// joins on whatever the kernel picks, which is often not the LAN the phone is on
/// and the hub then hears no queries.
///
/// `iface` of `None` keeps the old `INADDR_ANY` join. If the interface join is
/// refused we retry on `INADDR_ANY` so discovery degrades to the previous
/// behaviour rather than failing outright.
pub fn bind_mdns_socket_on(iface: Option<Ipv4Addr>) -> BmpResult<tokio::net::UdpSocket> {
    use socket2::{Domain, Protocol, SockAddr, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    s.bind(&SockAddr::from(SocketAddr::from((
        Ipv4Addr::UNSPECIFIED,
        MDNS_PORT,
    ))))?;
    match iface {
        Some(iface) if iface != Ipv4Addr::UNSPECIFIED => {
            if s.join_multicast_v4(&MDNS_GROUP_V4, &iface).is_err() {
                s.join_multicast_v4(&MDNS_GROUP_V4, &Ipv4Addr::UNSPECIFIED)?;
            }
        }
        _ => {
            s.join_multicast_v4(&MDNS_GROUP_V4, &Ipv4Addr::UNSPECIFIED)?;
        }
    }
    s.set_nonblocking(true)?;
    tokio::net::UdpSocket::from_std(s.into()).map_err(BmpError::Io)
}

/// A socket for *browsing* (`scan_hubs`), bound to an **ephemeral** local port
/// rather than 5353.
///
/// On Android the system `mdnsd` (SELinux user `mdnsr`) permanently owns 5353 next
/// to the app. A browser that binds 5353 can still *send* its query, but the hub's
/// unicast mDNS reply to `phone:5353` races with `mdnsd` for delivery and frequently
/// never reaches the app socket, so `recv_from` starves and the list comes back empty.
/// The hub answers by unicasting back to the querier's source address/port
/// ([`run_responder`]), so browsing from a port only this app owns makes the reply
/// land unambiguously. Sending a multicast query needs no bind to 5353 and no group
/// join, so this is strictly more reliable on every target.
pub fn bind_browse_socket() -> BmpResult<tokio::net::UdpSocket> {
    use socket2::{Domain, Protocol, SockAddr, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.bind(&SockAddr::from(SocketAddr::from((
        Ipv4Addr::UNSPECIFIED,
        0,
    ))))?;
    s.set_nonblocking(true)?;
    tokio::net::UdpSocket::from_std(s.into()).map_err(BmpError::Io)
}

/// Whether an inbound mDNS message is a browse query this hub should answer:
/// a request (the QR bit clear, so not an answer we looped back ourselves) for
/// the BMP service type.
pub fn is_bmp_query(msg: &Message) -> bool {
    let service = MDNS_SERVICE_TYPE.trim_end_matches('.');
    !msg.response && msg.queries.iter().any(|q| q == service)
}

/// The hub side of discovery: keep a fresh announcement on the wire and answer
/// browse queries, so a phone that opens "Find PCs" any time after the hub
/// started still sees it.
///
/// The one-shot `announce()` cannot work for a late browser — mDNS is not
/// store-and-forward, so a query sent seconds after startup gets no reply. This
/// task listens on 5353 and unicasts the full announcement back to each querier
/// (survives client isolation better than hoping it catches a multicast),
/// re-announces to the group every `period` for browsers that did not query,
/// and returns once `stop` is set. Best-effort like the announcer: send and
/// parse errors are ignored, never fatal to the hub.
pub async fn run_responder(
    sock: std::sync::Arc<tokio::net::UdpSocket>,
    instance: String,
    info: HubInfo,
    ip: Ipv4Addr,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    use std::sync::atomic::Ordering;
    use tokio::time::{Duration, Instant};

    let announce = build_announce(&instance, &info, ip);
    let group = SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT));
    let mut buf = [0u8; 1024];
    let period = Duration::from_secs(30);
    let mut next = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let now = Instant::now();
        if now >= next {
            let _ = sock.send_to(&announce, group).await;
            next = now + period;
        }
        let wait = next.saturating_duration_since(Instant::now());
        match tokio::time::timeout(wait, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                if n <= 12 {
                    continue;
                }
                let Ok(msg) = parse(&buf[..n]) else { continue };
                if is_bmp_query(&msg) {
                    let _ = sock.send_to(&announce, from).await;
                }
            }
            Ok(Err(_)) => return, // socket gone
            Err(_) => {}          // re-announce deadline reached
        }
    }
}

/// Discover datagrams are padded to at least this, so the reply is never larger
/// than the question and a hub cannot be used to amplify traffic.
const DISCOVER_PAYLOAD: usize = 256;

/// "Is there a hub here?" for networks that drop multicast, which many home
/// routers and phone hotspots do.
pub fn discover_packet() -> Vec<u8> {
    bmp_common::encode_packet_plain(
        &bmp_common::Header::new(bmp_common::MsgKind::Discover, 0),
        &[0u8; DISCOVER_PAYLOAD],
    )
}

pub fn is_discover(packet: &[u8]) -> bool {
    packet.len() >= bmp_common::HEADER_LEN + DISCOVER_PAYLOAD
}

pub fn announce_reply(hub: &HubInfo) -> Vec<u8> {
    let mut w = bmp_common::Writer::new();
    let name: String = hub.name.chars().take(40).collect();
    w.text(&name).text(&hub.version).text(&hub.fingerprint).u16(hub.port);
    bmp_common::encode_packet_plain(
        &bmp_common::Header::new(bmp_common::MsgKind::Announce, 0),
        &w.finish(),
    )
}

pub fn read_announce(packet: &[u8], from: SocketAddr) -> BmpResult<DiscoveredHub> {
    let h = bmp_common::decode_header(packet)?;
    if h.kind != bmp_common::MsgKind::Announce as u8 {
        return Err(BmpError::Protocol("not an announce"));
    }
    let end = bmp_common::HEADER_LEN + h.payload_len as usize;
    let mut r = bmp_common::Reader::new(&packet[bmp_common::HEADER_LEN..end]);
    let name = r.text()?;
    Ok(DiscoveredHub {
        instance: name.clone(),
        name,
        version: r.text()?,
        fingerprint: r.text()?,
        protocol_version: PROTOCOL_VERSION,
        addr: SocketAddr::new(from.ip(), r.u16()?),
        seen: true,
    })
}

/// Ask every address in `targets` and collect the hubs that answer in `window`.
pub async fn broadcast_browse(
    targets: &[SocketAddr],
    window: std::time::Duration,
) -> BmpResult<Vec<DiscoveredHub>> {
    let socket = tokio::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    socket.set_broadcast(true)?;
    let ask = discover_packet();
    let deadline = tokio::time::Instant::now() + window;
    let mut again = tokio::time::interval(std::time::Duration::from_millis(400));
    let mut found: Vec<DiscoveredHub> = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return Ok(found),
            _ = again.tick() => {
                for t in targets {
                    let _ = socket.send_to(&ask, t).await;
                }
            }
            r = socket.recv_from(&mut buf) => {
                let Ok((n, from)) = r else { continue };
                if let Ok(hub) = read_announce(&buf[..n], from) {
                    if !found.iter().any(|h| h.addr == hub.addr) {
                        found.push(hub);
                    }
                }
            }
        }
    }
}


/// A hub's self-description for the TXT records.
pub fn hub_info(name: &str, version: &str, fingerprint: &str, port: u16) -> HubInfo {
    HubInfo {
        name: name.to_string(),
        version: version.to_string(),
        fingerprint: fingerprint.to_string(),
        port,
        protocol_version: PROTOCOL_VERSION,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hub() -> HubInfo {
        hub_info("Living Room PC", "0.1.0", "A1B2-C3D4-E5F6-0708", 48090)
    }

    #[test]
    fn a_query_is_a_ptr_question_for_the_bmp_service() {
        let q = build_query();
        let m = parse(&q).unwrap();
        assert!(!m.response, "a query has the QR bit clear");
        assert_eq!(m.queries, vec![MDNS_SERVICE_TYPE.trim_end_matches('.')]);
        assert!(m.records.is_empty());
    }

    #[test]
    fn an_announce_carries_the_service_instance_address_and_port() {
        let ip = Ipv4Addr::new(192, 168, 1, 40);
        let bytes = build_announce("Living Room PC", &hub(), ip);
        let m = parse(&bytes).unwrap();
        assert!(m.response);
        assert_eq!(m.records.len(), 4, "PTR + SRV + TXT + A");
        let ptr = m.records.iter().find(|r| r.rtype == TYPE_PTR).unwrap();
        let target = read_name(&ptr.rdata, &mut 0usize).unwrap();
        assert_eq!(target, format!("Living Room PC.{MDNS_SERVICE_TYPE}").trim_end_matches('.'));
        let hubs = hubs_from_message(&m, Some(ip));
        assert_eq!(hubs.len(), 1);
        let h = &hubs[0];
        assert_eq!(h.instance, "Living Room PC");
        assert_eq!(h.name, "Living Room PC");
        assert_eq!(h.fingerprint, "A1B2-C3D4-E5F6-0708");
        assert_eq!(h.protocol_version, PROTOCOL_VERSION);
        assert_eq!(h.addr.port(), 48090);
        assert_eq!(h.addr.ip(), std::net::IpAddr::V4(ip));
    }

    #[test]
    fn an_announce_without_an_address_is_not_reported_as_a_hub() {
        // No A record *and* no datagram source address: nothing to connect to, so
        // the phone must not show an entry it cannot reach.
        let bytes = build_announce("PC", &hub(), Ipv4Addr::new(10, 0, 0, 5));
        let mut m = parse(&bytes).unwrap();
        m.records.retain(|r| r.rtype != TYPE_A);
        assert!(hubs_from_message(&m, None).is_empty());
        // with either one it is a real hub.
        assert_eq!(hubs_from_message(&m, Some(Ipv4Addr::new(10, 0, 0, 9))).len(), 1);
    }

    #[test]
    fn compression_pointers_are_followed() {
        // Hand-built: an answer whose RDATA points back into its own name using
        // the 0xC0 pointer encoding, exactly as real responders do.
        let mut v = vec![0u8; 12];
        v[6] = 0;
        v[7] = 1; // ANCOUNT = 1
        let name_at = v.len();
        write_name(MDNS_SERVICE_TYPE, &mut v);
        write_u16(TYPE_PTR, &mut v);
        write_u16(CLASS_IN, &mut v);
        v.extend_from_slice(&120u32.to_be_bytes());
        // RDLENGTH 2: a pointer back to the owner name, as real responders emit.
        write_u16(2, &mut v);
        v.extend_from_slice(&[0xC0, name_at as u8]);
        let m = parse(&v).unwrap();
        assert_eq!(m.records.len(), 1);
        // The pointer resolves to the service name itself, which needs the whole
        // message rather than the 2 byte rdata.
        assert_eq!(
            m.name_in(&m.records[0], 0).unwrap(),
            MDNS_SERVICE_TYPE.trim_end_matches('.')
        );
        assert_eq!(m.records[0].rdata, vec![0xC0, name_at as u8]);
    }

    #[test]
    fn a_pointer_loop_is_refused_instead_of_spinning() {
        // Offset 2 points at offset 2: a hostile or buggy responder must not be
        // able to hang the browser.
        let rdata = vec![0xC0, 0x02, 0xC0, 0x02];
        assert!(read_name(&rdata, &mut 0usize).is_err());
    }

    #[test]
    fn an_out_of_range_pointer_is_refused() {
        let rdata = vec![0xC0, 0xFE];
        assert!(read_name(&rdata, &mut 0usize).is_err());
    }

    #[test]
    fn the_source_address_is_used_when_no_a_record_is_present() {
        // Strip the A record from an announcement; the hub must still be usable.
        let bytes = build_announce("PC", &hub(), Ipv4Addr::new(192, 0, 2, 1));
        let mut m = parse(&bytes).unwrap();
        m.records.retain(|r| r.rtype != TYPE_A);
        let h = &hubs_from_message(&m, Some(Ipv4Addr::new(192, 168, 7, 9)))[0];
        assert_eq!(h.addr.ip(), std::net::IpAddr::V4(Ipv4Addr::new(192, 168, 7, 9)));
    }

    #[test]
    fn names_with_dots_in_labels_survive() {
        let bytes = build_announce("Jake's PC (2.4 GHz)", &hub(), Ipv4Addr::new(1, 2, 3, 4));
        let m = parse(&bytes).unwrap();
        let h = &hubs_from_message(&m, Some(Ipv4Addr::new(1, 2, 3, 4)))[0];
        assert_eq!(h.instance, "Jake's PC (2.4 GHz)");
    }

    #[test]
    fn a_truncated_message_is_an_error_not_a_panic() {
        let mut bytes = build_announce("PC", &hub(), Ipv4Addr::new(1, 1, 1, 1));
        bytes.truncate(bytes.len() - 8);
        assert!(parse(&bytes).is_err());
        assert!(parse(&[1, 2, 3]).is_err());
        // all zeros is a legal *empty* message, not a malformed one: 40 bytes of
        // nothing must produce nothing, and must not index past the buffer.
        let empty = parse(&[0u8; 40]).unwrap();
        assert!(empty.queries.is_empty() && empty.records.is_empty());
        assert!(parse(&[0u8; 11]).is_err());
        // a record claiming more rdata than the datagram holds
        assert!(parse(&[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0xff, 0, 1]).is_err());
    }

    #[test]
    fn txt_pairs_round_trip() {
        let mut out = Vec::new();
        let pairs = vec![
            ("nm".to_string(), "Hub".to_string()),
            ("fp".to_string(), "AA11-BB22-CC33-DD44".to_string()),
        ];
        write_txt(&pairs, &mut out);
        assert_eq!(read_txt(&out), pairs);
    }

    #[test]
    fn a_goodbye_expires_the_record() {
        let bytes = build_goodbye("PC");
        let m = parse(&bytes).unwrap();
        let ptr = m.records.iter().find(|r| r.rtype == TYPE_PTR).unwrap();
        assert_eq!(ptr.ttl, 0, "a goodbye must have a zero TTL");
    }

    #[tokio::test]
    async fn the_browse_socket_never_binds_port_5353() {
        // Regression: browsing on Android must avoid 5353 (system mdnsd owns it and
        // swallows the hub's unicast reply). The browse socket is ephemeral, so the
        // reply lands on a port only this app owns.
        let s = bind_browse_socket().unwrap();
        assert_ne!(
            s.local_addr().unwrap().port(),
            MDNS_PORT,
            "browse must not bind the shared 5353 port"
        );
    }

    #[test]
    fn a_browse_query_is_the_only_thing_the_responder_answers() {
        // The phone's browse sends a PTR query: that is what we must reply to.
        let q = parse(&build_query()).unwrap();
        assert!(is_bmp_query(&q), "a PTR query for the bmp service is answered");
        // An announcement (a response) must not trigger a reply — otherwise the
        // hub answers its own loopback and every peer on the chatty 5353 port.
        let a = parse(&build_announce("PC", &hub(), Ipv4Addr::new(192, 0, 2, 1))).unwrap();
        assert!(!is_bmp_query(&a), "responses are not queries");
        // A query for some other service is not ours.
        let mut other = q.clone();
        other.queries = vec!["_http._tcp.local".to_string()];
        assert!(!is_bmp_query(&other), "we only answer the bmp service");
    }
}
