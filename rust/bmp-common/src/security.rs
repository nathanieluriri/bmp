//! Pairing and session security.
//!
//! BMP runs on a LAN, which is not a trusted network: any device on the same
//! Wi-Fi can spoof UDP, so the hub cannot simply "trust packets from 192.168.x".
//! Every session is authenticated and encrypted.
//!
//! Handshake (source-initiated):
//!
//! 1. Source -> Hub  `Hello`    : identity pubkey + ephemeral pubkey
//! 2. Hub -> Source  `HelloAck` : identity pubkey + ephemeral pubkey
//! 3. Both sides compute
//!    `ikm = X25519(eph_s, eph_h) || X25519(id_s, id_h)`, then
//!    HKDF-SHA256(ikm, salt = sha256(transcript), info = "bmp-session-v1")
//!    giving a 32 byte session key, plus a 6 digit Short Authentication String
//!    (SAS) derived from that key and the transcript.
//! 4. Both screens show the SAS; the user confirms they match. That detects an
//!    on-path attacker. A `PairConfirm` token then proves key possession.
//!
//! Transcript ordering is always source-then-hub (by announced role, not by
//! arrival order), so both peers derive identical keys even if messages cross.
//!
//! Identity keys are long-lived and stored per device (trust-on-first-use). If
//! a previously stored peer presents a different identity key the session is
//! still derived but flagged `key_changed`, so the UI can require a fresh
//! confirmation instead of silently connecting.
//!
//! Audio datagrams are sealed with AES-256-GCM using the header as additional
//! authenticated data and `session_id || seq` as the nonce, so replay and
//! sequence tampering fail authentication. The header's own CRC lets the
//! receiver discard corrupt datagrams before paying for an AEAD attempt.

use crate::error::{BmpError, BmpResult};
use crate::protocol::{
    decode_header, encode_header, seq_class_matches, seq_counter, seq_namespace, Header, Hello,
    MsgKind, Reader, Writer, FLAG_ENCRYPTED, HEADER_LEN, SEQ_CLASS_BIT, SEQ_COUNTER_MASK,
    SEQ_DIR_BIT, SEQ_NAMESPACES,
};
use aes_gcm::aead::{Aead, Payload};
use aes_gcm::aead::generic_array::typenum::U12;
use aes_gcm::aead::generic_array::GenericArray;
use aes_gcm::{Aes256Gcm, KeyInit};
use hmac::{Hmac, Mac};
use hkdf::Hkdf;
use rand::{Rng, RngCore, SeedableRng};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

pub const ROLE_HUB: u8 = 1;
pub const ROLE_SOURCE: u8 = 2;

const INFO_SESSION: &[u8] = b"bmp-session-v1";
const INFO_CONFIRM: &[u8] = b"bmp-confirm-v1";

/// Long-lived per-device X25519 key pair.
pub struct Identity {
    secret: StaticSecret,
    public: PublicKey,
}

impl Identity {
    pub fn generate() -> Self {
        Self::from_rng(&mut rand::rngs::StdRng::from_entropy())
    }

    pub fn from_rng(rng: &mut impl RngCore) -> Self {
        let mut bytes = [0u8; 32];
        rng.fill_bytes(&mut bytes);
        Self::from_seed(bytes)
    }

    /// Deterministic construction, for tests and reproducible fixtures.
    ///
    /// Note that X25519 clamps the scalar (high bit set, low three bits of the
    /// first byte cleared), so seeds that differ only in those bits describe
    /// the *same* key pair. Prefer [`Identity::from_label`] when deriving
    /// identities from small integers.
    pub fn from_seed(mut seed: [u8; 32]) -> Self {
        // The all-zero scalar yields an all-zero public key (small subgroup),
        // which would make every such identity indistinguishable.
        if seed.iter().all(|&b| b == 0) {
            seed[0] = 1;
        }
        let secret = StaticSecret::from(seed);
        let public = PublicKey::from(&secret);
        Self { secret, public }
    }

    /// Deterministic identity from an arbitrary label, hashed so that short
    /// labels cannot collide after scalar clamping.
    pub fn from_label(label: &str) -> Self {
        Self::from_seed(sha256(label.as_bytes()))
    }

    pub fn public_bytes(&self) -> [u8; 32] {
        self.public.to_bytes()
    }

    /// Key agreement against a peer's public key.
    pub fn diffie_hellman(&self, peer: &PublicKey) -> x25519_dalek::SharedSecret {
        self.secret.diffie_hellman(peer)
    }

    /// 19 character display fingerprint (`A1B2-C3D4-E5F6-789A`).
    pub fn fingerprint(&self) -> String {
        fingerprint_of(self.public.as_bytes())
    }

    /// Short stable id derived from the public key (informational only; peers
    /// are tracked by [`DeviceId`], which survives key rotation).
    pub fn key_id(&self) -> [u8; 8] {
        let d = sha256(self.public.as_bytes());
        let mut id = [0u8; 8];
        id.copy_from_slice(&d[0..8]);
        id
    }

    /// The [`DeviceId`] this identity presents to peers.
    ///
    /// Same eight bytes as the display fingerprint, so a user reading the
    /// fingerprint and a developer reading a log line see the same value. Every
    /// entry point (CLI, Flutter bridge) must use this, otherwise the same
    /// `--identity` would pair as two different devices.
    pub fn device_id(&self) -> DeviceId {
        DeviceId(self.key_id())
    }

    /// Persist as hex. Refuses to overwrite: losing this key silently breaks
    /// every paired device's trust-on-first-use record.
    pub fn save(&self, path: &Path) -> BmpResult<()> {
        use std::io::Write;
        if path.exists() {
            return Err(BmpError::Pairing(
                "identity file already exists; refusing to overwrite".into(),
            ));
        }
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir)?;
            }
        }
        let mut bytes = self.secret.to_bytes();
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut f = std::fs::File::create(path)?;
        f.write_all(hex.as_bytes())?;
        f.write_all(b"\n")?;
        bytes.zeroize();
        Ok(())
    }

    pub fn load(path: &Path) -> BmpResult<Self> {
        let s = std::fs::read_to_string(path)?;
        let s = s.trim().to_string();
        if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(BmpError::Pairing(
                "identity file must be 64 hex characters".into(),
            ));
        }
        let mut seed = [0u8; 32];
        for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
            let part = std::str::from_utf8(chunk).map_err(|_| BmpError::Pairing("bad hex".into()))?;
            seed[i] = u8::from_str_radix(part, 16)
                .map_err(|_| BmpError::Pairing("identity file is not hex".into()))?;
        }
        Ok(Self::from_seed(seed))
    }

    pub fn load_or_create(path: &Path) -> BmpResult<Self> {
        if path.exists() {
            Identity::load(path)
        } else {
            let id = Identity::generate();
            id.save(path)?;
            Ok(id)
        }
    }
}

/// Stable per-install identifier, generated once and stored next to the
/// identity key. Deliberately unrelated to the key material so that a replaced
/// identity key is detected as `key_changed` instead of an unknown device.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceId(pub [u8; 8]);

impl DeviceId {
    pub fn random(rng: &mut impl RngCore) -> Self {
        let mut b = [0u8; 8];
        rng.fill_bytes(&mut b);
        DeviceId(b)
    }

    pub fn hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Load, creating and persisting a new id when absent.
    pub fn load_or_create(path: &Path) -> BmpResult<Self> {
        if path.exists() {
            let s = std::fs::read_to_string(path)?;
            let s = s.trim().to_string();
            if s.len() != 16 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(BmpError::Pairing("device id file is corrupt".into()));
            }
            let mut b = [0u8; 8];
            for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
                let part = std::str::from_utf8(chunk).map_err(|_| BmpError::Pairing("bad hex".into()))?;
                b[i] = u8::from_str_radix(part, 16)
                    .map_err(|_| BmpError::Pairing("bad hex".into()))?;
            }
            Ok(DeviceId(b))
        } else {
            let mut rng = rand::rngs::StdRng::from_entropy();
            let id = DeviceId::random(&mut rng);
            if let Some(dir) = path.parent() {
                if !dir.as_os_str().is_empty() {
                    std::fs::create_dir_all(dir)?;
                }
            }
            std::fs::write(path, format!("{}\n", id.hex()))?;
            Ok(id)
        }
    }
}

/// A device that has been paired.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PeerRecord {
    pub device_id: [u8; 8],
    pub identity_pub: [u8; 32],
    pub name: String,
    pub platform: String,
    pub added_unix_ms: u64,
    pub last_seen_unix_ms: u64,
}

impl PeerRecord {
    pub fn fingerprint(&self) -> String {
        fingerprint_of(&self.identity_pub)
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// JSON-backed set of trusted peers.
pub struct PeerStore {
    path: PathBuf,
    peers: BTreeMap<String, PeerRecord>,
}

impl PeerStore {
    pub fn open(path: impl Into<PathBuf>) -> BmpResult<Self> {
        let path = path.into();
        let mut peers = BTreeMap::new();
        if path.exists() {
            let raw = std::fs::read_to_string(&path)?;
            if !raw.trim().is_empty() {
                peers = serde_json::from_str(&raw)
                    .map_err(|e| BmpError::Pairing(format!("corrupt peer store: {e}")))?;
            }
        }
        Ok(Self { path, peers })
    }

    fn key(device_id: &[u8; 8]) -> String {
        device_id.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn get(&self, device_id: &[u8; 8]) -> Option<&PeerRecord> {
        self.peers.get(&Self::key(device_id))
    }

    pub fn list(&self) -> Vec<&PeerRecord> {
        self.peers.values().collect()
    }

    pub fn len(&self) -> usize {
        self.peers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }

    pub fn trust(&mut self, rec: PeerRecord) -> BmpResult<()> {
        self.peers.insert(Self::key(&rec.device_id), rec);
        self.flush()
    }

    pub fn untrust(&mut self, device_id: &[u8; 8]) -> BmpResult<bool> {
        let removed = self.peers.remove(&Self::key(device_id)).is_some();
        if removed {
            self.flush()?;
        }
        Ok(removed)
    }

    pub fn touch(&mut self, device_id: &[u8; 8]) {
        if let Some(p) = self.peers.get_mut(&Self::key(device_id)) {
            p.last_seen_unix_ms = now_ms();
        }
    }

    pub fn flush(&self) -> BmpResult<()> {
        if let Some(dir) = self.path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir)?;
            }
        }
        let raw = serde_json::to_string_pretty(&self.peers)
            .map_err(|e| BmpError::Pairing(e.to_string()))?;
        // Write-then-rename: a crash mid-save cannot destroy the store.
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, raw)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

/// In-progress handshake bound to one long-lived identity.
pub struct Handshake<'a> {
    role: u8,
    identity: &'a Identity,
    eph: StaticSecret,
    local_hello: Hello,
    local_bytes: Vec<u8>,
    peer: Option<(Hello, Vec<u8>)>,
}

impl<'a> Handshake<'a> {
    pub fn start(
        role: u8,
        identity: &'a Identity,
        device_id: DeviceId,
        name: &str,
        platform: &str,
        capabilities: u32,
        rng: &mut impl RngCore,
    ) -> Self {
        let mut seed = [0u8; 32];
        rng.fill_bytes(&mut seed);
        let eph = StaticSecret::from(seed);
        let eph_pub = PublicKey::from(&eph);

        let hello = Hello {
            role,
            identity_pub: identity.public_bytes(),
            ephemeral_pub: eph_pub.to_bytes(),
            device_name: name.to_string(),
            platform: platform.to_string(),
            device_id: device_id.0,
            capabilities,
        };
        let mut w = Writer::new();
        hello.write(&mut w);
        Self {
            role,
            identity,
            eph,
            local_hello: hello,
            local_bytes: w.finish(),
            peer: None,
        }
    }

    pub fn role(&self) -> u8 {
        self.role
    }

    pub fn local_message(&self) -> &Hello {
        &self.local_hello
    }

    pub fn local_bytes(&self) -> &[u8] {
        &self.local_bytes
    }

    /// Wrap our hello in a datagram the peer can route by kind.
    pub fn local_packet(&self) -> Vec<u8> {
        let kind = if self.role == ROLE_SOURCE {
            MsgKind::Hello
        } else {
            MsgKind::HelloAck
        };
        let mut h = Header::new(kind, 0);
        h.ts_us = now_ms() * 1000;
        encode_packet_plain(&h, &self.local_bytes)
    }

    /// Register the peer's hello. Role confusion and reflected keys are refused
    /// here rather than producing a self-derived "shared" secret later.
    pub fn peer_message(&mut self, bytes: &[u8]) -> BmpResult<&Hello> {
        let payload = if bytes.len() >= HEADER_LEN
            && decode_header(bytes).map(|h| h.kind == MsgKind::Hello as u8 || h.kind == MsgKind::HelloAck as u8).unwrap_or(false)
        {
            let h = decode_header(bytes)?;
            bytes[HEADER_LEN..HEADER_LEN + h.payload_len as usize].to_vec()
        } else {
            bytes.to_vec()
        };
        let h = Hello::read(&mut Reader::new(&payload))?;
        if h.role == self.role {
            return Err(BmpError::Pairing(
                "peer announced our own role (split-brain or loopback)".into(),
            ));
        }
        if h.ephemeral_pub == self.local_hello.ephemeral_pub {
            return Err(BmpError::Pairing("reflected ephemeral key".into()));
        }
        if h.identity_pub == self.local_hello.identity_pub {
            return Err(BmpError::Pairing("peer claims our identity key".into()));
        }
        self.peer = Some((h, payload));
        Ok(&self.peer.as_ref().expect("just set").0)
    }

    /// Derive the session keys.
    pub fn finish(self, stored_peer: Option<&PeerRecord>) -> BmpResult<Session> {
        let (peer, peer_bytes) = self
            .peer
            .ok_or_else(|| BmpError::Pairing("handshake incomplete: no peer hello".into()))?;

        let we_are_source = self.role == ROLE_SOURCE;
        let peer_eph = PublicKey::from(peer.ephemeral_pub);
        let peer_id = PublicKey::from(peer.identity_pub);

        // Ephemeral DH: forward secrecy for this session.
        // Identity DH: authentication, because only the true peer holds the
        // matching long-lived secret.
        let ecdh_eph = self.eph.diffie_hellman(&peer_eph);
        let ecdh_id = self.identity.diffie_hellman(&peer_id);

        let mut ikm = Vec::with_capacity(64);
        ikm.extend_from_slice(ecdh_eph.as_bytes());
        ikm.extend_from_slice(ecdh_id.as_bytes());

        let (src_bytes, hub_bytes) = if we_are_source {
            (&self.local_bytes, &peer_bytes)
        } else {
            (&peer_bytes, &self.local_bytes)
        };
        let mut transcript = Vec::with_capacity(src_bytes.len() + hub_bytes.len());
        transcript.extend_from_slice(src_bytes);
        transcript.extend_from_slice(hub_bytes);

        let salt = sha256(&transcript);
        let hk = Hkdf::<Sha256>::new(Some(&salt[0..16]), &ikm);

        let mut key = [0u8; 32];
        hk.expand(INFO_SESSION, &mut key)
            .map_err(|_| BmpError::Pairing("hkdf expand failed".into()))?;
        let mut confirm_key = [0u8; 32];
        hk.expand(INFO_CONFIRM, &mut confirm_key)
            .map_err(|_| BmpError::Pairing("hkdf expand failed".into()))?;
        ikm.zeroize();

        let sas_code = u32::from_be_bytes(first4(&sha256(&joined(&key, b"bmp-sas", &transcript)))) % 1_000_000;
        let session_id = u32::from_be_bytes(first4(&sha256(&joined(&key, b"bmp-sid", &transcript))));
        let confirm_token = hmac16(&confirm_key, b"bmp-confirm-v1", &transcript);

        Ok(Session {
            session_id,
            stream_id: 1,
            key,
            confirm_key,
            sas_code,
            confirm_token,
            peer_name: peer.device_name.clone(),
            peer_platform: peer.platform.clone(),
            peer_capabilities: peer.capabilities,
            peer_fingerprint: fingerprint_of(&peer.identity_pub),
            device_id: peer.device_id,
            key_changed: stored_peer.map(|p| p.identity_pub != peer.identity_pub).unwrap_or(false),
            is_new_pair: stored_peer.is_none(),
        })
    }
}

fn first4(b: &[u8; 32]) -> [u8; 4] {
    let mut a = [0u8; 4];
    a.copy_from_slice(&b[0..4]);
    a
}

fn joined(a: &[u8], b: &[u8], c: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(a.len() + b.len() + c.len());
    v.extend_from_slice(a);
    v.extend_from_slice(b);
    v.extend_from_slice(c);
    v
}

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().into()
}

fn hmac16(key: &[u8; 32], tag: &[u8], data: &[u8]) -> [u8; 16] {
    let mut mac: Hmac<Sha256> =
        Mac::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(tag);
    mac.update(data);
    let out = mac.finalize().into_bytes();
    let mut t = [0u8; 16];
    t.copy_from_slice(&out[0..16]);
    t
}

fn fingerprint_of(pubkey: &[u8; 32]) -> String {
    let d = sha256(pubkey);
    format!(
        "{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}",
        d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
    )
}

/// Build an unencrypted datagram (used by the pre-session handshake only).
pub fn encode_packet_plain(h: &Header, payload: &[u8]) -> Vec<u8> {
    let mut hh = *h;
    hh.payload_len = payload.len() as u16;
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    encode_header(&hh, &mut out);
    out.extend_from_slice(payload);
    out
}

/// 12 byte AES-GCM nonce.
type GcmNonce = GenericArray<u8, U12>;

/// Bytes of the datagram header used as additional authenticated data.
pub const AAD_LEN: usize = 30;

/// An established, mutually authenticated session.
pub struct Session {
    pub session_id: u32,
    pub stream_id: u32,
    key: [u8; 32],
    confirm_key: [u8; 32],
    /// 6 digit code to display on both devices.
    pub sas_code: u32,
    confirm_token: [u8; 16],
    pub peer_name: String,
    pub peer_platform: String,
    pub peer_capabilities: u32,
    pub peer_fingerprint: String,
    pub device_id: [u8; 8],
    /// A previously trusted peer presented a different identity key.
    pub key_changed: bool,
    /// No stored record existed for this peer.
    pub is_new_pair: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.key.zeroize();
        self.confirm_key.zeroize();
    }
}

impl Session {
    pub fn fingerprint(&self) -> &str {
        &self.peer_fingerprint
    }

    pub fn sas_display(&self) -> String {
        format!("{:06}", self.sas_code)
    }

    pub fn confirm_token(&self) -> [u8; 16] {
        self.confirm_token
    }

    /// Constant-time check of the peer's proof of key possession.
    pub fn verify_confirm(&self, token: &[u8; 16]) -> bool {
        self.confirm_token.ct_eq(token).into()
    }

    pub fn supports(&self, capability: u32) -> bool {
        self.peer_capabilities & capability != 0
    }

    fn cipher(&self) -> BmpResult<Aes256Gcm> {
        Aes256Gcm::new_from_slice(&self.key)
            .map_err(|_| BmpError::Pairing("session key length invalid".into()))
    }

    fn nonce(&self, seq: u64) -> GcmNonce {
        let mut n = [0u8; 12];
        n[0..4].copy_from_slice(&self.session_id.to_be_bytes());
        n[4..12].copy_from_slice(&seq.to_be_bytes());
        GcmNonce::clone_from_slice(&n)
    }

    /// Seal a payload into a complete datagram. The header is AAD, so the
    /// sequence number cannot be altered without detection.
    pub fn seal(&self, mut header: Header, plaintext: &[u8]) -> BmpResult<Vec<u8>> {
        header.session = self.session_id;
        header.flags |= FLAG_ENCRYPTED;
        header.payload_len = plaintext.len() as u16;

        // AAD covers magic..ts_us only. payload_len is excluded because it
        // changes when the tag is appended, and it is implicitly bound anyway:
        // the ciphertext length *is* the payload length.
        header.payload_len = 0;
        let mut hdr = Vec::with_capacity(HEADER_LEN);
        encode_header(&header, &mut hdr);

        let ct = self
            .cipher()?
            .encrypt(
                &self.nonce(header.seq),
                Payload {
                    msg: plaintext,
                    aad: &hdr[0..AAD_LEN],
                },
            )
            .map_err(|_| BmpError::Pairing("seal failed".into()))?;

        header.payload_len = ct.len() as u16;
        let mut out = Vec::with_capacity(HEADER_LEN + ct.len());
        encode_header(&header, &mut out);
        out.extend_from_slice(&ct);
        Ok(out)
    }

    /// Authenticate and decrypt one received datagram.
    pub fn open(&self, packet: &[u8]) -> BmpResult<(Header, Vec<u8>)> {
        let header = decode_header(packet)?;
        if header.session != self.session_id {
            return Err(BmpError::UnknownKeyId(header.session));
        }
        let end = HEADER_LEN + header.payload_len as usize;
        if end > packet.len() {
            return Err(BmpError::Protocol("payload truncated"));
        }
        let pt = self
            .cipher()?
            .decrypt(
                &self.nonce(header.seq),
                Payload {
                    msg: &packet[HEADER_LEN..end],
                    aad: &packet[0..AAD_LEN],
                },
            )
            .map_err(|_| BmpError::AuthFailed {
                seq: Some(header.seq),
            })?;
        Ok((header, pt))
    }

    /// Convenience for the receiver's replay window: is this sequence fresh?
    pub fn is_fresh_seq(prev: Option<u64>, seq: u64) -> bool {
        match prev {
            None => true,
            Some(p) => seq > p,
        }
    }
}

/// Per-namespace send counters.
///
/// One value per namespace, so a session can never seal two different plaintexts
/// under one `(session_id, seq)` nonce. Counters are never reset while the
/// session key lives: [`SendSeq::reset`] is only legal when the key is being
/// destroyed.
#[derive(Clone, Debug)]
pub struct SendSeq {
    /// `true` when this side is the hub, so its packets carry [`SEQ_DIR_BIT`].
    is_hub: bool,
    counters: [u64; SEQ_NAMESPACES],
}

impl SendSeq {
    pub const fn for_hub() -> Self {
        Self {
            is_hub: true,
            counters: [0; SEQ_NAMESPACES],
        }
    }

    pub const fn for_source() -> Self {
        Self {
            is_hub: false,
            counters: [0; SEQ_NAMESPACES],
        }
    }

    fn slot(&self, control: bool) -> usize {
        ((self.is_hub as usize) << 1) | (control as usize)
    }

    /// Consume and return the next sequence number in a namespace.
    ///
    /// Counters are 1-based so `0` (the value `Header::new` leaves behind) is
    /// never a legitimate wire value: a forgotten assignment is visible rather
    /// than silent.
    pub fn next(&mut self, control: bool) -> u64 {
        let ns = self.slot(control);
        let n = self.counters[ns] + 1;
        // 2^62 packets at 100 per second is about 1.5e9 years, so this is a
        // guard against a bug, not a reachable state. Saturating instead of
        // panicking would reuse a nonce, which is strictly worse.
        assert!(
            n <= SEQ_COUNTER_MASK,
            "bmp: sequence counter for namespace {ns} is exhausted; refusing to reuse a nonce"
        );
        self.counters[ns] = n;
        ((ns as u64) << 62) | n
    }

    pub fn next_audio(&mut self) -> u64 {
        self.next(false)
    }

    pub fn next_control(&mut self) -> u64 {
        self.next(true)
    }

    /// Forget every counter. Only legal when the session key is being destroyed,
    /// because a reset would re-issue a nonce that key has already used.
    pub fn reset(&mut self) {
        self.counters = [0; SEQ_NAMESPACES];
    }
}

/// How many packets back one namespace remembers. 64 is one machine word and is
/// far wider than the reorder window the jitter buffer tolerates, so the guard
/// never rejects something the buffer would have played.
const REPLAY_WINDOW: u64 = 64;

/// One namespace's sliding window: the highest counter accepted so far plus a
/// bitmap of the 64 counters at or below it that have been seen.
#[derive(Copy, Clone, Debug)]
struct ReplayWindow {
    highest: Option<u64>,
    /// Bit `n` set means counter `highest - n` has been accepted.
    seen: u64,
}

impl ReplayWindow {
    const EMPTY: ReplayWindow = ReplayWindow {
        highest: None,
        seen: 0,
    };

    fn check(&mut self, counter: u64) -> ReplayVerdict {
        match self.highest {
            None => {
                self.highest = Some(counter);
                self.seen = 1;
                ReplayVerdict::Accept { newest: true }
            }
            Some(h) if counter > h => {
                let shift = counter - h;
                // A shift of 64 or more is a panic in debug Rust, so the
                // whole-window case is handled separately.
                self.seen = if shift >= REPLAY_WINDOW {
                    1
                } else {
                    (self.seen << shift) | 1
                };
                self.highest = Some(counter);
                ReplayVerdict::Accept { newest: true }
            }
            Some(h) => {
                let back = h - counter;
                if back >= REPLAY_WINDOW {
                    return ReplayVerdict::TooOld;
                }
                let bit = 1u64 << back;
                if self.seen & bit != 0 {
                    ReplayVerdict::Replay
                } else {
                    self.seen |= bit;
                    ReplayVerdict::Accept { newest: false }
                }
            }
        }
    }
}

/// What [`ReplayGuard::check`] decided.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReplayVerdict {
    /// Fresh in its namespace. `newest` is true only when it advanced that
    /// namespace's high-water mark, which is the only case allowed to move the
    /// peer's address.
    Accept { newest: bool },
    /// Already seen in this namespace: a duplicate or a reordered straggler.
    Replay,
    /// The direction bit says the peer sent our own packets back at us.
    Reflected,
    /// The control bit disagrees with the message kind.
    WrongClass,
    /// Older than the window can remember.
    TooOld,
}

impl ReplayVerdict {
    pub fn is_accept(self) -> bool {
        matches!(self, ReplayVerdict::Accept { .. })
    }

    pub fn is_newest(self) -> bool {
        matches!(self, ReplayVerdict::Accept { newest: true })
    }
}

/// Replay protection for one direction of one session.
///
/// Four windows, one per namespace. The direction bit is checked first, so a PC
/// guard can never accept anything from the two namespaces the PC itself sends
/// in: a reflected datagram is refused before it can touch a window.
#[derive(Clone, Debug)]
pub struct ReplayGuard {
    /// `true` when this side is the phone, so every accepted packet must carry
    /// [`SEQ_DIR_BIT`].
    expect_dir: bool,
    windows: [ReplayWindow; SEQ_NAMESPACES],
}

impl ReplayGuard {
    /// The PC's guard: accepts phone to PC packets only (direction bit clear).
    pub fn for_pc() -> Self {
        Self {
            expect_dir: false,
            windows: [ReplayWindow::EMPTY; SEQ_NAMESPACES],
        }
    }

    /// The phone's guard: accepts PC to phone packets only (direction bit set).
    pub fn for_phone() -> Self {
        Self {
            expect_dir: true,
            windows: [ReplayWindow::EMPTY; SEQ_NAMESPACES],
        }
    }

    /// Forget every window. Only legal when the session key is being destroyed.
    pub fn reset(&mut self) {
        self.windows = [ReplayWindow::EMPTY; SEQ_NAMESPACES];
    }

    /// Judge one authenticated header.
    ///
    /// Call this only after `Session::open` has succeeded: an unauthenticated
    /// datagram must never be able to move a window or the peer address.
    pub fn check(&mut self, seq: u64, kind: MsgKind) -> ReplayVerdict {
        let dir = (seq & SEQ_DIR_BIT) != 0;
        if dir != self.expect_dir {
            return ReplayVerdict::Reflected;
        }
        if !seq_class_matches(seq, kind) {
            return ReplayVerdict::WrongClass;
        }
        self.windows[seq_namespace(seq)].check(seq_counter(seq))
    }
}

/// Generate a random stream id for a new session.
pub fn random_stream_id(rng: &mut impl Rng) -> u32 {
    loop {
        let v: u32 = rng.gen();
        if v != 0 {
            return v;
        }
    }
}
