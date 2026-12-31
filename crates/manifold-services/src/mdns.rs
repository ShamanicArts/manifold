//! Pure-MIT, zero-dependency RFC 6762 / RFC 6763 mDNS (Zeroconf / Bonjour) responder.
//!
//! Announces `_oscjson._tcp.local.` and `_manifold._tcp.local.` on `224.0.0.251:5353`
//! so Chataigne, TouchDesigner, OpenStageControl, Android NSD, and iOS Bonjour
//! auto-discover the single-port Manifold Session Hub with zero IP typing.
//!
//! Strictly opt-in and runs entirely off the audio thread. Fails gracefully if the
//! host OS blocks multicast UDP port 5353.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

pub const MDNS_MULTICAST_V4: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
pub const MDNS_PORT: u16 = 5353;

const DNS_TYPE_A: u16 = 1;
const DNS_TYPE_PTR: u16 = 12;
const DNS_TYPE_TXT: u16 = 16;
const DNS_TYPE_SRV: u16 = 33;
const DNS_TYPE_ANY: u16 = 255;
const DNS_CLASS_IN: u16 = 1;
const DNS_CACHE_FLUSH: u16 = 0x8000;

/// One DNS-SD service advertisement announced over mDNS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MdnsServiceSpec {
    /// Service type without `.local.` suffix, e.g. `"_oscjson._tcp"` or `"_manifold._tcp"`.
    pub service_type: String,
    /// Human-readable instance name, e.g. `"Manifold Session Hub"`.
    pub instance_name: String,
    /// Hostname label without `.local.`, e.g. `"studio-host"`.
    pub host_label: String,
    /// Advertised IPv4 address.
    pub ipv4: Ipv4Addr,
    /// Advertised TCP port (e.g. `4780`).
    pub port: u16,
    /// TXT key=value strings (e.g. `["path=/", "version=1"]`).
    pub txt: Vec<String>,
}

fn push_dns_name(out: &mut Vec<u8>, name: &str) {
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() {
            continue;
        }
        let bytes = label.as_bytes();
        let len = bytes.len().min(63);
        out.push(len as u8);
        out.extend_from_slice(&bytes[..len]);
    }
    out.push(0);
}

fn push_rr(out: &mut Vec<u8>, name: &str, rr_type: u16, class_bits: u16, ttl: u32, rdata: &[u8]) {
    push_dns_name(out, name);
    out.extend_from_slice(&rr_type.to_be_bytes());
    out.extend_from_slice(&class_bits.to_be_bytes());
    out.extend_from_slice(&ttl.to_be_bytes());
    out.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
    out.extend_from_slice(rdata);
}

/// Encode an RFC 6762 unsolicited response packet advertising all given services
/// (`ttl = 120` for live announcements, `ttl = 0` for RFC 6762 §10.1 goodbye).
pub fn encode_mdns_response(services: &[MdnsServiceSpec], ttl: u32) -> Vec<u8> {
    let mut records = Vec::new();
    let mut answer_count: u16 = 0;

    for svc in services {
        let svc_fqdn = format!("{}.local", svc.service_type.trim_end_matches('.'));
        let inst_fqdn = format!("{}.{svc_fqdn}", svc.instance_name);
        let host_fqdn = format!("{}.local", svc.host_label.trim_end_matches('.'));

        // 1. PTR: _service._tcp.local -> Instance._service._tcp.local
        let mut ptr_rdata = Vec::new();
        push_dns_name(&mut ptr_rdata, &inst_fqdn);
        push_rr(
            &mut records,
            &svc_fqdn,
            DNS_TYPE_PTR,
            DNS_CLASS_IN,
            ttl,
            &ptr_rdata,
        );
        answer_count = answer_count.saturating_add(1);

        // 2. SRV: Instance._service._tcp.local -> priority=0 weight=0 port host.local
        let mut srv_rdata = Vec::new();
        srv_rdata.extend_from_slice(&0u16.to_be_bytes());
        srv_rdata.extend_from_slice(&0u16.to_be_bytes());
        srv_rdata.extend_from_slice(&svc.port.to_be_bytes());
        push_dns_name(&mut srv_rdata, &host_fqdn);
        push_rr(
            &mut records,
            &inst_fqdn,
            DNS_TYPE_SRV,
            DNS_CLASS_IN | DNS_CACHE_FLUSH,
            ttl,
            &srv_rdata,
        );
        answer_count = answer_count.saturating_add(1);

        // 3. TXT: Instance._service._tcp.local -> length-prefixed key=value strings
        let mut txt_rdata = Vec::new();
        if svc.txt.is_empty() {
            txt_rdata.push(0);
        } else {
            for entry in &svc.txt {
                let bytes = entry.as_bytes();
                let len = bytes.len().min(255);
                txt_rdata.push(len as u8);
                txt_rdata.extend_from_slice(&bytes[..len]);
            }
        }
        push_rr(
            &mut records,
            &inst_fqdn,
            DNS_TYPE_TXT,
            DNS_CLASS_IN | DNS_CACHE_FLUSH,
            ttl,
            &txt_rdata,
        );
        answer_count = answer_count.saturating_add(1);

        // 4. A: host.local -> IPv4
        push_rr(
            &mut records,
            &host_fqdn,
            DNS_TYPE_A,
            DNS_CLASS_IN | DNS_CACHE_FLUSH,
            ttl,
            &svc.ipv4.octets(),
        );
        answer_count = answer_count.saturating_add(1);
    }

    let mut packet = Vec::with_capacity(12 + records.len());
    // Header: ID=0, Flags=0x8400 (QR=1, AA=1), QDCOUNT=0, ANCOUNT, NSCOUNT=0, ARCOUNT=0
    packet.extend_from_slice(&0u16.to_be_bytes());
    packet.extend_from_slice(&0x8400u16.to_be_bytes());
    packet.extend_from_slice(&0u16.to_be_bytes());
    packet.extend_from_slice(&answer_count.to_be_bytes());
    packet.extend_from_slice(&0u16.to_be_bytes());
    packet.extend_from_slice(&0u16.to_be_bytes());
    packet.extend_from_slice(&records);
    packet
}

fn read_dns_name(buf: &[u8], start: usize) -> Option<(String, usize)> {
    let mut parts = Vec::new();
    let mut pos = start;
    let mut jumped = false;
    let mut end_pos = start;
    let mut hops = 0usize;

    while pos < buf.len() && hops < 64 {
        hops += 1;
        let len = buf[pos];
        if len == 0 {
            if !jumped {
                end_pos = pos + 1;
            }
            return Some((parts.join("."), end_pos));
        }
        if (len & 0xc0) == 0xc0 {
            if pos + 1 >= buf.len() {
                return None;
            }
            let ptr = (((len & 0x3f) as usize) << 8) | (buf[pos + 1] as usize);
            if !jumped {
                end_pos = pos + 2;
                jumped = true;
            }
            pos = ptr;
            continue;
        }
        let label_len = len as usize;
        let next = pos + 1 + label_len;
        if next > buf.len() {
            return None;
        }
        parts.push(String::from_utf8_lossy(&buf[pos + 1..next]).to_ascii_lowercase());
        pos = next;
    }
    None
}

/// Extract `(qname_lowercase, qtype)` questions from an incoming mDNS query packet.
pub fn parse_mdns_questions(packet: &[u8]) -> Vec<(String, u16)> {
    if packet.len() < 12 {
        return Vec::new();
    }
    let flags = u16::from_be_bytes([packet[2], packet[3]]);
    // Ignore responses (QR bit == 1).
    if (flags & 0x8000) != 0 {
        return Vec::new();
    }
    let qdcount = u16::from_be_bytes([packet[4], packet[5]]) as usize;
    let mut pos = 12usize;
    let mut out = Vec::with_capacity(qdcount.min(16));
    for _ in 0..qdcount.min(32) {
        let Some((name, next)) = read_dns_name(packet, pos) else {
            break;
        };
        if next + 4 > packet.len() {
            break;
        }
        let qtype = u16::from_be_bytes([packet[next], packet[next + 1]]);
        out.push((name, qtype));
        pos = next + 4;
    }
    out
}

/// Background mDNS responder handle. Sends RFC 6762 goodbye packets and stops cleanly on Drop.
pub struct MdnsResponder {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MdnsResponder {
    /// Start announcing `services` over IPv4 multicast mDNS (`224.0.0.251:5353`).
    pub fn start(services: Vec<MdnsServiceSpec>) -> Result<Self, String> {
        if services.is_empty() {
            return Err("At least one mDNS service spec is required".into());
        }
        let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MDNS_PORT))
            .or_else(|_| UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)))
            .map_err(|e| format!("mDNS UDP bind failed: {e}"))?;
        let _ = socket.join_multicast_v4(&MDNS_MULTICAST_V4, &Ipv4Addr::UNSPECIFIED);
        let _ = socket.set_multicast_loop_v4(true);
        let _ = socket.set_read_timeout(Some(Duration::from_millis(150)));

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let dest = SocketAddr::V4(SocketAddrV4::new(MDNS_MULTICAST_V4, MDNS_PORT));

        let handle = std::thread::Builder::new()
            .name("manifold-mdns".into())
            .spawn(move || {
                let announce = encode_mdns_response(&services, 120);
                let _ = socket.send_to(&announce, dest);
                let targets: Vec<String> = services
                    .iter()
                    .flat_map(|s| {
                        let st = format!("{}.local", s.service_type.trim_end_matches('.'))
                            .to_ascii_lowercase();
                        let inst = format!("{}.{st}", s.instance_name).to_ascii_lowercase();
                        let host = format!("{}.local", s.host_label.trim_end_matches('.'))
                            .to_ascii_lowercase();
                        [st, inst, host, "_services._dns-sd._udp.local".to_owned()]
                    })
                    .collect();

                let mut buf = [0u8; 2048];
                while !stop_flag.load(Ordering::Acquire) {
                    if let Ok((n, _peer)) = socket.recv_from(&mut buf) {
                        let questions = parse_mdns_questions(&buf[..n]);
                        let matched = questions.iter().any(|(qname, qtype)| {
                            matches!(
                                *qtype,
                                DNS_TYPE_PTR
                                    | DNS_TYPE_SRV
                                    | DNS_TYPE_TXT
                                    | DNS_TYPE_A
                                    | DNS_TYPE_ANY
                            ) && targets.iter().any(|t| t == qname)
                        });
                        if matched {
                            let _ = socket.send_to(&announce, dest);
                        }
                    }
                }
                let goodbye = encode_mdns_response(&services, 0);
                let _ = socket.send_to(&goodbye, dest);
            })
            .map_err(|e| format!("Failed to spawn mDNS thread: {e}"))?;

        Ok(Self {
            stop,
            handle: Some(handle),
        })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for MdnsResponder {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_oscjson_and_manifold_mdns_packets_and_parses_queries() {
        let specs = vec![
            MdnsServiceSpec {
                service_type: "_oscjson._tcp".into(),
                instance_name: "Manifold Hub".into(),
                host_label: "studio-host".into(),
                ipv4: Ipv4Addr::new(192, 168, 1, 42),
                port: 4780,
                txt: vec!["path=/".into()],
            },
            MdnsServiceSpec {
                service_type: "_manifold._tcp".into(),
                instance_name: "Manifold Hub".into(),
                host_label: "studio-host".into(),
                ipv4: Ipv4Addr::new(192, 168, 1, 42),
                port: 4780,
                txt: vec!["version=1".into()],
            },
        ];
        let pkt = encode_mdns_response(&specs, 120);
        // Header: QR=1, AA=1 (0x8400), ANCOUNT=8 (4 RRs x 2 services)
        assert_eq!(u16::from_be_bytes([pkt[2], pkt[3]]), 0x8400);
        assert_eq!(u16::from_be_bytes([pkt[6], pkt[7]]), 8);
        // Responses are ignored by parse_mdns_questions.
        assert!(parse_mdns_questions(&pkt).is_empty());

        // Build a standard PTR query for _oscjson._tcp.local
        let mut query = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        push_dns_name(&mut query, "_oscjson._tcp.local");
        query.extend_from_slice(&DNS_TYPE_PTR.to_be_bytes());
        query.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
        let qs = parse_mdns_questions(&query);
        assert_eq!(qs, vec![("_oscjson._tcp.local".to_owned(), DNS_TYPE_PTR)]);

        let goodbye = encode_mdns_response(&specs, 0);
        assert_eq!(u16::from_be_bytes([goodbye[6], goodbye[7]]), 8);
    }
}
