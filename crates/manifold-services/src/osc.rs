//! Bounded OSC receive queue on the control worker. Capture one wall-to-steady
//! clock pair for the session so a change to system time cannot move pending
//! groups. Keep raw 32.32 NTP words through decoding and dispatch.

use super::{MAX_EVENTS, MAX_PAYLOAD};
use rosc::{OscMessage, OscPacket, OscType};
use serde_json::{Value, json};
use std::time::{Duration, Instant, SystemTime};

const IMMEDIATE: u64 = 1;
const MAX_MESSAGES: usize = 64;
const MAX_DEPTH: usize = 8;
const SECOND: i128 = 1i128 << 32;
const MAX_LEAD: i128 = 60 * SECOND;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum LatePolicy {
    Dispatch,
    Drop,
}

impl LatePolicy {
    pub(super) fn parse(value: &Value) -> Result<Self, String> {
        match value {
            Value::Null => Ok(Self::Dispatch),
            Value::String(v) if v == "dispatch" => Ok(Self::Dispatch),
            Value::String(v) if v == "drop" => Ok(Self::Drop),
            _ => Err("OSC latePolicy must be dispatch or drop".into()),
        }
    }
}

fn ticks(time: Duration) -> i128 {
    (i128::from(time.as_secs()) * SECOND) + i128::from(time.subsec_nanos()) * SECOND / 1_000_000_000
}

struct Group {
    socket: u64,
    tag: u64,
    due: i128,
    messages: Vec<Value>,
}

pub(super) struct Schedule {
    epoch_ticks: i128,
    origin: Instant,
    serial: u64,
    waiting: Vec<Group>,
}

impl Schedule {
    pub(super) fn new() -> Self {
        let epoch_ticks = 2_208_988_800 * SECOND
            + ticks(
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default(),
            );
        Self {
            epoch_ticks,
            origin: Instant::now(),
            serial: 0,
            waiting: vec![],
        }
    }

    pub(super) fn now(&self) -> i128 {
        self.epoch_ticks + ticks(self.origin.elapsed())
    }

    pub(super) fn cancel(&mut self, id: u64) {
        self.waiting.retain(|group| group.socket != id);
    }

    pub(super) fn len(&self) -> usize {
        self.waiting.iter().map(|group| group.messages.len()).sum()
    }

    /// Each equal-timetag unit in one datagram is a single queue entry.
    /// Validate the entire datagram before accepting any of its messages.
    pub(super) fn receive(
        &mut self,
        id: u64,
        peer: &str,
        bytes: &[u8],
        now: i128,
        late: LatePolicy,
    ) -> Result<usize, &'static str> {
        let mut messages = vec![];
        decode(bytes, 0, None, &mut messages)?;
        let mut groups: Vec<Group> = vec![];
        let mut dropped = 0;
        for (tag, message) in messages {
            // Unfold the era nearest the session clock, including the 2036
            // rollover. The 1 tag is reserved for immediate dispatch.
            let due = if tag == IMMEDIATE {
                now
            } else {
                now + i128::from(tag.wrapping_sub(now as u64) as i64)
            };
            if due - now > MAX_LEAD {
                return Err("OSC deadline exceeds 60 seconds");
            }
            if due < now && late == LatePolicy::Drop {
                dropped += 1;
                continue;
            }
            let event = to_event(id, peer, message);
            if let Some(group) = groups.iter_mut().find(|group| group.tag == tag) {
                group.messages.push(event);
            } else {
                groups.push(Group {
                    socket: id,
                    tag,
                    due,
                    messages: vec![event],
                });
            }
        }
        let incoming: usize = groups.iter().map(|group| group.messages.len()).sum();
        if self.len() + incoming > MAX_EVENTS {
            return Ok(dropped + incoming);
        }
        for mut group in groups {
            if bytes.starts_with(b"#bundle\0") {
                self.serial = self.serial.wrapping_add(1);
                let count = group.messages.len();
                let tag = group.tag;
                for (index, event) in group.messages.iter_mut().enumerate() {
                    event["bundle"] = json!({"id":self.serial, "index":index,"count":count,
                        "seconds":(tag>>32) as u32,"fractional":tag as u32,"late":group.due<now});
                }
            }
            let pos = self.waiting.partition_point(|entry| entry.due <= group.due);
            self.waiting.insert(pos, group);
        }
        Ok(dropped)
    }

    pub(super) fn ready(&mut self, now: i128) -> impl Iterator<Item = Vec<Value>> + '_ {
        let count = self.waiting.partition_point(|group| group.due <= now);
        self.waiting.drain(..count).map(|group| group.messages)
    }
}

// Bound depth before invoking rosc, whose bundle decoder is recursive. Parse
// only bundle framing here. Each isolated message is still decoded by rosc.
fn decode(
    bytes: &[u8],
    depth: usize,
    parent: Option<u64>,
    out: &mut Vec<(u64, OscMessage)>,
) -> Result<(), &'static str> {
    const MALFORMED: &str = "Malformed OSC packet";
    if bytes.first() == Some(&b'/') {
        if out.len() >= MAX_MESSAGES {
            return Err("OSC bundle exceeds 64 messages");
        }
        let Ok(([], OscPacket::Message(message))) = rosc::decoder::decode_udp(bytes) else {
            return Err(MALFORMED);
        };
        out.push((parent.unwrap_or(IMMEDIATE), message));
        return Ok(());
    }
    if depth >= MAX_DEPTH {
        return Err("OSC bundle exceeds 8 levels");
    }
    let Some((header, mut body)) = bytes.split_at_checked(16) else {
        return Err(MALFORMED);
    };
    if !header.starts_with(b"#bundle\0") {
        return Err(MALFORMED);
    }
    let raw = u64::from_be_bytes(header[8..].try_into().map_err(|_| MALFORMED)?);
    let tag = if raw == IMMEDIATE { parent } else { Some(raw) };
    if let (Some(outer), Some(inner)) = (parent, tag)
        && (inner.wrapping_sub(outer) as i64) < 0
    {
        return Err("OSC child precedes enclosing bundle");
    }
    while !body.is_empty() {
        let (size, data) = body.split_at_checked(4).ok_or(MALFORMED)?;
        let n = u32::from_be_bytes(size.try_into().map_err(|_| MALFORMED)?) as usize;
        if n == 0 || !n.is_multiple_of(4) {
            return Err(MALFORMED);
        }
        let (element, remaining) = data.split_at_checked(n).ok_or(MALFORMED)?;
        decode(element, depth + 1, tag, out)?;
        body = remaining;
    }
    Ok(())
}

fn to_event(id: u64, peer: &str, message: OscMessage) -> Value {
    let args = message
        .args
        .into_iter()
        .map(|a| match a {
            OscType::Float(v) => json!(v),
            OscType::Double(v) => json!(v),
            OscType::Int(v) => json!(v),
            OscType::Long(v) => json!(v),
            OscType::Bool(v) => json!(v),
            OscType::String(v) => json!(v),
            _ => Value::Null,
        })
        .collect::<Vec<_>>();
    json!({"type":"osc","id":id,"peer":peer,"path":message.addr,"args":args})
}

pub(super) fn encode_bundle(command: &Value) -> Result<Vec<u8>, String> {
    let word = |name: &str| {
        command["timeTag"][name]
            .as_u64()
            .and_then(|w| u32::try_from(w).ok())
            .ok_or("Expected OSC NTP u32 seconds and fractional words")
    };
    let messages = command["messages"]
        .as_array()
        .filter(|v| (1..=MAX_MESSAGES).contains(&v.len()))
        .ok_or("Expected 1 to 64 OSC messages")?;
    let mut bytes = b"#bundle\0".to_vec();
    bytes.extend(word("seconds")?.to_be_bytes());
    bytes.extend(word("fractional")?.to_be_bytes());
    for message in messages {
        let encoded = super::encode_osc(
            message["path"].as_str().ok_or("Missing OSC path")?,
            &message["args"],
        )?;
        if bytes.len() + 4 + encoded.len() > MAX_PAYLOAD {
            return Err("Payload exceeds 16 KiB".into());
        }
        bytes.extend((encoded.len() as u32).to_be_bytes());
        bytes.extend(encoded);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServiceSession;
    use rosc::{OscBundle, OscTime};

    const NOW: i128 = 3_950_000_000 * SECOND;

    fn message(addr: &str) -> OscPacket {
        OscPacket::Message(OscMessage {
            addr: addr.into(),
            args: vec![OscType::Float(0.5)],
        })
    }

    fn bundle(tag: u64, content: Vec<OscPacket>) -> OscPacket {
        OscPacket::Bundle(OscBundle {
            timetag: OscTime {
                seconds: (tag >> 32) as u32,
                fractional: tag as u32,
            },
            content,
        })
    }

    fn encode(packet: OscPacket) -> Vec<u8> {
        rosc::encoder::encode(&packet).unwrap()
    }

    #[test]
    fn nested_deadlines_preserve_wire_order_and_never_release_early() {
        let mut queue = Schedule::new();
        let at = NOW + SECOND / 2 + 1;
        let later = at + SECOND;
        let bytes = encode(bundle(
            at as u64,
            vec![
                message("/a"),
                bundle(later as u64, vec![message("/c")]),
                bundle(IMMEDIATE, vec![message("/b")]),
            ],
        ));
        assert_eq!(
            queue.receive(4, "port", &bytes, NOW, LatePolicy::Dispatch),
            Ok(0)
        );
        assert_eq!(queue.len(), 3);
        assert!(queue.ready(at - 1).next().is_none());
        let ready = queue.ready(at).collect::<Vec<_>>();
        assert_eq!(ready.len(), 1);
        let group = &ready[0];
        assert_eq!(group.len(), 2);
        assert_eq!(group[0]["path"], "/a");
        assert_eq!(group[1]["path"], "/b");
        assert_eq!(group[0]["bundle"]["id"], group[1]["bundle"]["id"]);
        assert_eq!(group[1]["bundle"]["index"], 1);
        assert_eq!(group[0]["bundle"]["count"], 2);
        assert_eq!(group[0]["bundle"]["fractional"], 0x80000001u32);
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.ready(later).next().unwrap()[0]["path"], "/c");
    }

    #[test]
    fn late_policy_applies_on_receipt_and_preserves_immediate_and_era_rollover() {
        let mut queue = Schedule::new();
        let now = (1i128 << 64) - SECOND;
        let past = encode(bundle((now - 1) as u64, vec![message("/a"), message("/b")]));
        assert_eq!(
            queue.receive(1, "port", &past, now, LatePolicy::Drop),
            Ok(2)
        );
        assert_eq!(queue.len(), 0);
        assert_eq!(
            queue.receive(1, "port", &past, now, LatePolicy::Dispatch),
            Ok(0)
        );
        let group = queue.ready(now).next().unwrap();
        assert_eq!(group[0]["bundle"]["late"], true);
        let immediate = encode(bundle(1, vec![message("/now")]));
        queue
            .receive(1, "port", &immediate, now, LatePolicy::Drop)
            .unwrap();
        let event = queue.ready(now).next().unwrap();
        assert_eq!(event[0]["bundle"]["fractional"], 1);
        assert_eq!(event[0]["bundle"]["seconds"], 0);
        let future = encode(bundle(5, vec![message("/next-era")]));
        queue
            .receive(1, "port", &future, now, LatePolicy::Drop)
            .unwrap();
        assert!(queue.ready(now + SECOND + 4).next().is_none());
        assert_eq!(
            queue.ready(now + 2 * SECOND).next().unwrap()[0]["path"],
            "/next-era"
        );
    }

    #[test]
    fn invalid_or_oversized_datagrams_never_leak_a_prefix() {
        let mut queue = Schedule::new();
        let mut deep = message("/deep");
        for _ in 0..=MAX_DEPTH {
            deep = bundle(1, vec![deep]);
        }
        let mut truncated = encode(bundle(1, vec![message("/a"), message("/b")]));
        truncated.pop();
        for bytes in [
            truncated,
            encode(deep),
            encode(bundle(1, vec![message("/x"); MAX_MESSAGES + 1])),
            encode(bundle(
                NOW as u64,
                vec![
                    message("/x"),
                    bundle((NOW - 1) as u64, vec![message("/bad")]),
                ],
            )),
            encode(bundle(
                (NOW + MAX_LEAD + 1) as u64,
                vec![message("/too-far")],
            )),
        ] {
            assert!(
                queue
                    .receive(1, "port", &bytes, NOW, LatePolicy::Dispatch)
                    .is_err()
            );
            assert_eq!(queue.len(), 0);
        }
    }

    #[test]
    fn both_scheduled_and_output_capacity_preserve_whole_groups() {
        let mut session = ServiceSession::new();
        let full = encode(bundle(
            (NOW + SECOND) as u64,
            vec![message("/one"); MAX_MESSAGES],
        ));
        for id in [1, 2] {
            assert_eq!(
                session
                    .osc
                    .receive(id, "port", &full, NOW, LatePolicy::Dispatch),
                Ok(0)
            );
        }
        assert_eq!(
            session
                .osc
                .receive(3, "port", &full, NOW, LatePolicy::Dispatch),
            Ok(MAX_MESSAGES)
        );
        assert_eq!(session.osc.len(), MAX_EVENTS);
        session.osc.cancel(1);
        for _ in 0..=MAX_MESSAGES {
            session.emit(json!({"type":"udp"}));
        }
        session.dispatch_osc(NOW + SECOND);
        assert_eq!(session.dropped, MAX_MESSAGES as u64);
        assert_eq!(session.events.len(), MAX_MESSAGES + 1);
        assert!(session.events.iter().all(|e| e["type"] == "udp"));
    }

    #[test]
    fn socket_close_cancels_only_its_own_deadlines() {
        let mut session = ServiceSession::new();
        let socket = session
            .request(&json!({"operation":"osc.bind","address":"127.0.0.1:0"}))
            .unwrap();
        let id = socket["id"].as_u64().unwrap();
        let future = encode(bundle((NOW + 1) as u64, vec![message("/later")]));
        for lane in [id, id + 1] {
            session
                .osc
                .receive(lane, "port", &future, NOW, LatePolicy::Dispatch)
                .unwrap();
        }
        session
            .request(&json!({"operation":"socket.close","id":id}))
            .unwrap();
        let inspection = session
            .request(&json!({"operation":"session.inspect"}))
            .unwrap();
        assert_eq!(inspection["scheduledOsc"], 1);
        session.dispatch_osc(NOW + 1);
        assert_eq!(session.events[0]["id"], id + 1);
    }

    #[test]
    fn service_loopback_delivers_an_ordered_pair_at_the_requested_tick() {
        let mut session = ServiceSession::new();
        let socket = session
            .request(&json!({"operation":"osc.bind","latePolicy":"drop","address":"127.0.0.1:0"}))
            .unwrap();
        let mut command = json!({"operation":"osc.sendBundle","id":socket["id"],"address":socket["address"],
            "timeTag":{"seconds":3_950_000_000u32,"fractional":u32::MAX},
            "messages":[{"path":"/pitch","args":[330]},{"path":"/gate","args":[true]}]});
        session.request(&command).unwrap();
        let target = NOW + i128::from(u32::MAX);
        for _ in 0..100 {
            session.poll_at(target - 1);
            if session.osc.len() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(session.events.is_empty());
        assert_eq!(session.osc.len(), 2);
        session.poll_at(target);
        assert_eq!(session.events.len(), 2);
        assert_eq!(session.events[0]["path"], "/pitch");
        assert_eq!(session.events[1]["args"][0], true);
        assert_eq!(session.events[0]["bundle"]["fractional"], u32::MAX);
        assert_eq!(session.events[0]["bundle"]["late"], false);
        command["timeTag"]["fractional"] = json!(1u64 << 32);
        assert!(session.request(&command).is_err());
        assert!(
            session
                .request(
                    &json!({"operation":"osc.bind","address":"127.0.0.1:0","latePolicy":"other"})
                )
                .is_err()
        );
    }
}
