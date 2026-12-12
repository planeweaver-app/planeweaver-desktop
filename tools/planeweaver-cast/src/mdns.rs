//! Finding Cast receivers with mDNS, from mDNS's own port.
//!
//! # Why this exists
//!
//! `tvpipe::discover` browses as a "legacy unicast" resolver: it sends its
//! PTR questions from an ephemeral port and expects the receiver to answer
//! that port (RFC 6762 §6.7). The Google TV this tool is tested against does
//! not answer those queries at all, while the identical question from source
//! port 5353 is answered within milliseconds (the evidence is in
//! `docs/casting-player-view.md`). tvpipe 0.4.1 has no option for the source
//! port, so this module sends the browse itself from 5353 and reads the
//! multicast answers.
//!
//! The socket shares 5353 with the system responder instead of taking it:
//! `SO_REUSEADDR` and `SO_REUSEPORT` are set before the bind, the way Avahi
//! does it. If the bind is still refused, the caller keeps whatever tvpipe
//! found.
//!
//! This is deliberately a browse, not a second discovery stack: PTR for the
//! service, then SRV, TXT and A to turn an instance into a name and an
//! address. Anything it cannot read is ignored, never raised.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};

/// The Cast service type, as DNS-SD spells it.
pub const CAST_SERVICE: &str = "_googlecast._tcp.local";

const MDNS_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;

const TYPE_A: u16 = 1;
const TYPE_PTR: u16 = 12;
const TYPE_TXT: u16 = 16;
const TYPE_SRV: u16 = 33;

/// One Cast receiver found on the LAN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundCast {
    /// The name the receiver advertises (`fn=` in its TXT record), or the
    /// instance label when it advertises none.
    pub name: String,
    /// The IPv4 address the receiver's A record carries.
    pub address: String,
    /// The Cast Streaming port (8009 on every receiver seen so far).
    pub port: u16,
}

/// The record data this browse understands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RData {
    Ptr(String),
    Srv { port: u16, target: String },
    Txt(Vec<Vec<u8>>),
    A(Ipv4Addr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    name: String,
    rtype: u16,
    data: RData,
}

/// Everything read during the browse, deduplicated.
#[derive(Debug, Default)]
struct Cache {
    records: Vec<Record>,
    /// Who first announced an instance, for a receiver whose SRV target has
    /// no A record in the answers we heard.
    sources: HashMap<String, IpAddr>,
}

impl Cache {
    fn insert(&mut self, from: IpAddr, message: &Message) {
        for record in &message.records {
            if let RData::Ptr(target) = &record.data {
                self.sources.entry(target.clone()).or_insert(from);
            }
            // SRV and TXT are unique records: a newer one replaces the old.
            // A records for one host may be split across packets, and PTRs
            // are shared, so those only gain a record when it is new.
            if matches!(record.data, RData::Srv { .. } | RData::Txt(_)) {
                self.records
                    .retain(|old| !(old.name == record.name && old.rtype == record.rtype));
            }
            if !self.records.contains(record) {
                self.records.push(record.clone());
            }
        }
    }

    /// The receivers among the instances of `service`.
    fn found(&self, service: &str) -> Vec<FoundCast> {
        let mut found: Vec<FoundCast> = Vec::new();
        for record in &self.records {
            if record.rtype != TYPE_PTR || !record.name.eq_ignore_ascii_case(service) {
                continue;
            }
            let RData::Ptr(instance) = &record.data else {
                continue;
            };
            let Some((port, target)) = self.srv(instance) else {
                continue;
            };
            let Some(address) = self.address(target).or_else(|| self.source(instance)) else {
                continue;
            };
            let address = address.to_string();
            if found.iter().any(|seen| seen.address == address) {
                continue;
            }
            found.push(FoundCast {
                name: friendly_name(self.txt(instance), instance),
                address,
                port,
            });
        }
        found
    }

    fn srv(&self, instance: &str) -> Option<(u16, &str)> {
        self.records.iter().find_map(|record| match &record.data {
            RData::Srv { port, target } if record.name.eq_ignore_ascii_case(instance) => {
                Some((*port, target.as_str()))
            }
            _ => None,
        })
    }

    fn txt(&self, instance: &str) -> Option<&Vec<Vec<u8>>> {
        self.records.iter().find_map(|record| match &record.data {
            RData::Txt(strings) if record.name.eq_ignore_ascii_case(instance) => Some(strings),
            _ => None,
        })
    }

    fn address(&self, host: &str) -> Option<Ipv4Addr> {
        self.records.iter().find_map(|record| match &record.data {
            RData::A(address) if record.name.eq_ignore_ascii_case(host) => Some(*address),
            _ => None,
        })
    }

    fn source(&self, instance: &str) -> Option<Ipv4Addr> {
        self.sources
            .get(instance)
            .and_then(|address| match address {
                IpAddr::V4(address) => Some(*address),
                IpAddr::V6(_) => None,
            })
    }

    /// The follow-up questions the instances of `service` still need.
    fn questions(&self, service: &str) -> Vec<(String, u16)> {
        let mut questions = Vec::new();
        for record in &self.records {
            if record.rtype != TYPE_PTR || !record.name.eq_ignore_ascii_case(service) {
                continue;
            }
            let RData::Ptr(instance) = &record.data else {
                continue;
            };
            let srv = self.srv(instance);
            if srv.is_none() {
                questions.push((instance.clone(), TYPE_SRV));
            }
            if self.txt(instance).is_none() {
                questions.push((instance.clone(), TYPE_TXT));
            }
            if let Some((_, target)) = srv {
                if self.address(target).is_none() {
                    questions.push((target.to_string(), TYPE_A));
                }
            }
        }
        questions
    }
}

/// The name a person reads: the TXT `fn=` entry, else the instance label.
fn friendly_name(txt: Option<&Vec<Vec<u8>>>, instance: &str) -> String {
    if let Some(strings) = txt {
        for entry in strings {
            if let Some(value) = entry.strip_prefix(b"fn=".as_slice()) {
                let value = String::from_utf8_lossy(value).trim().to_string();
                if !value.is_empty() {
                    return value;
                }
            }
        }
    }
    instance.split('.').next().unwrap_or(instance).to_string()
}

/// Browse `_googlecast._tcp` for `timeout` and return what answered.
///
/// An empty list is a normal answer; only a socket that cannot be opened at
/// all is an error, and the caller then falls back to tvpipe's result.
pub fn browse_cast(timeout: Duration) -> Result<Vec<FoundCast>, String> {
    let interfaces = local_ipv4();
    let socket = shared_socket(&interfaces)?;
    let mut cache = Cache::default();
    let deadline = Instant::now() + timeout;
    let mut next_query = Instant::now();
    let mut interval = Duration::from_secs(1);
    let mut asked: HashMap<(String, u16), Instant> = HashMap::new();
    let mut id: u16 = 0x504c;
    let mut packet = [0u8; 9000];

    while Instant::now() < deadline {
        let now = Instant::now();
        if now >= next_query {
            id = id.wrapping_add(1);
            send_query(
                &socket,
                &interfaces,
                &query(id, &[(CAST_SERVICE.to_string(), TYPE_PTR)]),
            );
            next_query = now + interval;
            interval = interval.saturating_mul(2);
        }
        for question in cache.questions(CAST_SERVICE) {
            let key = (question.0.clone(), question.1);
            if asked
                .get(&key)
                .is_some_and(|asked_at| now.duration_since(*asked_at) < Duration::from_secs(1))
            {
                continue;
            }
            asked.insert(key, now);
            id = id.wrapping_add(1);
            send_query(&socket, &interfaces, &query(id, &[question]));
        }

        let wait = next_query
            .min(deadline)
            .saturating_duration_since(Instant::now());
        let _ = socket.set_read_timeout(Some(wait.max(Duration::from_millis(20))));
        match socket.recv_from(&mut packet) {
            Ok((length, from)) => {
                if let Some(message) = parse_message(&packet[..length]) {
                    cache.insert(from.ip(), &message);
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(error) => {
                // A browse that was interrupted is not worth failing over:
                // whatever was heard is still true.
                if cache.records.is_empty() {
                    return Err(format!("mDNS receive failed: {error}"));
                }
                break;
            }
        }
    }

    Ok(cache.found(CAST_SERVICE))
}

/// A socket on 5353 that shares the port with the system responder.
fn shared_socket(interfaces: &[Ipv4Addr]) -> Result<UdpSocket, String> {
    match plain_socket(interfaces) {
        Ok(socket) => Ok(socket),
        Err(first) => {
            #[cfg(target_os = "linux")]
            {
                linux_shared_socket(interfaces).map_err(|second| format!("{first}; {second}"))
            }
            #[cfg(not(target_os = "linux"))]
            {
                Err(first)
            }
        }
    }
}

/// The portable way first: bind 5353 and join the group per interface.
///
/// It works whenever nothing else holds 5353; when a system responder does,
/// Linux takes [`linux_shared_socket`] instead.
fn plain_socket(interfaces: &[Ipv4Addr]) -> Result<UdpSocket, String> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, MDNS_PORT))
        .map_err(|error| format!("cannot bind UDP port {MDNS_PORT}: {error}"))?;
    join_group(socket, interfaces)
}

fn join_group(socket: UdpSocket, interfaces: &[Ipv4Addr]) -> Result<UdpSocket, String> {
    let mut joined = 0;
    for interface in interfaces {
        if socket.join_multicast_v4(&MDNS_GROUP, interface).is_ok() {
            joined += 1;
        }
    }
    if joined == 0 {
        return Err("could not join the mDNS group on any interface".to_string());
    }
    Ok(socket)
}

/// Bind 5353 next to Avahi: `SO_REUSEADDR` and `SO_REUSEPORT` before bind.
#[cfg(target_os = "linux")]
fn linux_shared_socket(interfaces: &[Ipv4Addr]) -> Result<UdpSocket, String> {
    use std::os::fd::{FromRawFd, RawFd};

    let fd: RawFd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if fd < 0 {
        return Err(format!(
            "cannot open a UDP socket: {}",
            std::io::Error::last_os_error()
        ));
    }
    // From here on the socket is owned by `UdpSocket`, which closes it.
    let socket = unsafe { UdpSocket::from_raw_fd(fd) };
    set_flag(fd, libc::SO_REUSEADDR)?;
    set_flag(fd, libc::SO_REUSEPORT)?;

    let mut address: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    address.sin_family = libc::AF_INET as libc::sa_family_t;
    address.sin_port = MDNS_PORT.to_be();
    address.sin_addr.s_addr = 0;
    let bind = unsafe {
        libc::bind(
            fd,
            &address as *const libc::sockaddr_in as *const libc::sockaddr,
            std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t,
        )
    };
    if bind < 0 {
        return Err(format!(
            "cannot bind UDP port {MDNS_PORT}: {}",
            std::io::Error::last_os_error()
        ));
    }

    let mut joined = 0;
    for interface in interfaces {
        let mut request: libc::ip_mreq = unsafe { std::mem::zeroed() };
        request.imr_multiaddr.s_addr = in_addr(MDNS_GROUP);
        request.imr_interface.s_addr = in_addr(*interface);
        let joined_ok = unsafe {
            libc::setsockopt(
                fd,
                libc::IPPROTO_IP,
                libc::IP_ADD_MEMBERSHIP,
                &request as *const libc::ip_mreq as *const libc::c_void,
                std::mem::size_of::<libc::ip_mreq>() as libc::socklen_t,
            )
        } >= 0;
        if joined_ok {
            joined += 1;
        }
    }
    if joined == 0 {
        return Err("could not join the mDNS group on any interface".to_string());
    }
    Ok(socket)
}

#[cfg(target_os = "linux")]
fn set_flag(fd: std::os::fd::RawFd, option: libc::c_int) -> Result<(), String> {
    let enabled: libc::c_int = 1;
    let result = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            option,
            &enabled as *const libc::c_int as *const libc::c_void,
            std::mem::size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if result < 0 {
        Err(format!(
            "setsockopt {option}: {}",
            std::io::Error::last_os_error()
        ))
    } else {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn in_addr(address: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(address.octets())
}

/// The IPv4 addresses of the interfaces that can carry multicast.
#[cfg(unix)]
fn local_ipv4() -> Vec<Ipv4Addr> {
    let mut addresses = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return default_ipv4().into_iter().collect();
    }
    let mut current = list;
    while !current.is_null() {
        let entry = unsafe { &*current };
        current = entry.ifa_next;
        if entry.ifa_addr.is_null() {
            continue;
        }
        let family = unsafe { (*entry.ifa_addr).sa_family as i32 };
        let up = entry.ifa_flags & (libc::IFF_UP as libc::c_uint) != 0;
        let multicast = entry.ifa_flags & (libc::IFF_MULTICAST as libc::c_uint) != 0;
        let loopback = entry.ifa_flags & (libc::IFF_LOOPBACK as libc::c_uint) != 0;
        if family != libc::AF_INET || !up || !multicast || loopback {
            continue;
        }
        let address = unsafe { &*(entry.ifa_addr as *const libc::sockaddr_in) };
        addresses.push(Ipv4Addr::from(u32::from_be(address.sin_addr.s_addr)));
    }
    unsafe { libc::freeifaddrs(list) };
    if addresses.is_empty() {
        addresses.extend(default_ipv4());
    }
    addresses
}

/// The address the OS would use for the LAN, when it can be listed no other
/// way (and on Windows, where there is no `getifaddrs` here).
#[cfg(not(unix))]
fn local_ipv4() -> Vec<Ipv4Addr> {
    default_ipv4().into_iter().collect()
}

fn default_ipv4() -> Option<Ipv4Addr> {
    for peer in [Ipv4Addr::new(192, 0, 2, 1), MDNS_GROUP] {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        if socket.connect((peer, 9)).is_ok() {
            if let Ok(std::net::SocketAddr::V4(local)) = socket.local_addr() {
                if !local.ip().is_loopback() {
                    return Some(*local.ip());
                }
            }
        }
    }
    None
}

fn send_query(socket: &UdpSocket, interfaces: &[Ipv4Addr], bytes: &[u8]) {
    #[cfg(unix)]
    send_per_interface(socket, interfaces, bytes);
    #[cfg(not(unix))]
    {
        let _ = interfaces;
        let _ = socket.send_to(bytes, (MDNS_GROUP, MDNS_PORT));
    }
}

#[cfg(unix)]
fn send_per_interface(socket: &UdpSocket, interfaces: &[Ipv4Addr], bytes: &[u8]) {
    use std::os::fd::AsRawFd;
    let fd = socket.as_raw_fd();
    for interface in interfaces {
        let address = libc::in_addr {
            s_addr: u32::from_ne_bytes(interface.octets()),
        };
        let set = unsafe {
            libc::setsockopt(
                fd,
                libc::IPPROTO_IP,
                libc::IP_MULTICAST_IF,
                &address as *const libc::in_addr as *const libc::c_void,
                std::mem::size_of::<libc::in_addr>() as libc::socklen_t,
            )
        };
        if set >= 0 {
            let _ = socket.send_to(bytes, (MDNS_GROUP, MDNS_PORT));
        }
    }
}

/// One query message: every question is class IN.
fn query(id: u16, questions: &[(String, u16)]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(&id.to_be_bytes());
    bytes.extend_from_slice(&0u16.to_be_bytes());
    bytes.extend_from_slice(&(questions.len() as u16).to_be_bytes());
    bytes.extend_from_slice(&[0; 6]);
    for (name, qtype) in questions {
        for label in name.split('.').filter(|label| !label.is_empty()) {
            let label = &label.as_bytes()[..label.len().min(63)];
            bytes.push(label.len() as u8);
            bytes.extend_from_slice(label);
        }
        bytes.push(0);
        bytes.extend_from_slice(&qtype.to_be_bytes());
        bytes.extend_from_slice(&1u16.to_be_bytes());
    }
    bytes
}

/// One response: only its resource records matter here.
#[derive(Debug, Default)]
struct Message {
    records: Vec<Record>,
}

fn parse_message(bytes: &[u8]) -> Option<Message> {
    if bytes.len() < 12 {
        return None;
    }
    let flags = u16::from_be_bytes([bytes[2], bytes[3]]);
    // Responses only, and only a successful one: a query is not an answer.
    if flags & 0x8000 == 0 || flags & 0x000f != 0 {
        return None;
    }
    let questions = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let records = u16::from_be_bytes([bytes[6], bytes[7]]) as usize
        + u16::from_be_bytes([bytes[8], bytes[9]]) as usize
        + u16::from_be_bytes([bytes[10], bytes[11]]) as usize;
    let mut at = 12;
    for _ in 0..questions {
        let (_, next) = read_name(bytes, at)?;
        at = next.checked_add(4)?;
        if at > bytes.len() {
            return None;
        }
    }
    let mut message = Message::default();
    for _ in 0..records {
        let (name, next) = read_name(bytes, at)?;
        at = next;
        if at + 10 > bytes.len() {
            return None;
        }
        let rtype = u16::from_be_bytes([bytes[at], bytes[at + 1]]);
        let length = u16::from_be_bytes([bytes[at + 8], bytes[at + 9]]) as usize;
        let start = at + 10;
        let end = start.checked_add(length)?;
        if end > bytes.len() {
            return None;
        }
        let data = match rtype {
            TYPE_PTR => {
                let (target, _) = read_name(bytes, start)?;
                RData::Ptr(target)
            }
            TYPE_SRV if length >= 7 => {
                let port = u16::from_be_bytes([bytes[start + 4], bytes[start + 5]]);
                let (target, _) = read_name(bytes, start + 6)?;
                RData::Srv { port, target }
            }
            TYPE_TXT => RData::Txt(read_txt(&bytes[start..end])),
            TYPE_A if length == 4 => RData::A(Ipv4Addr::new(
                bytes[start],
                bytes[start + 1],
                bytes[start + 2],
                bytes[start + 3],
            )),
            _ => {
                at = end;
                continue;
            }
        };
        message.records.push(Record { name, rtype, data });
        at = end;
    }
    Some(message)
}

/// Read a (possibly compressed) name; return it and the offset after it.
fn read_name(bytes: &[u8], at: usize) -> Option<(String, usize)> {
    let mut labels: Vec<String> = Vec::new();
    let mut pos = at;
    let mut after: Option<usize> = None;
    let mut jumps = 0;
    loop {
        let length = *bytes.get(pos)?;
        if length & 0xc0 == 0xc0 {
            let second = *bytes.get(pos + 1)?;
            after.get_or_insert(pos + 2);
            jumps += 1;
            if jumps > 8 {
                return None;
            }
            pos = (((length & 0x3f) as usize) << 8) | second as usize;
            continue;
        }
        if length & 0xc0 != 0 {
            return None;
        }
        let length = length as usize;
        if length == 0 {
            after.get_or_insert(pos + 1);
            break;
        }
        let label = bytes.get(pos + 1..pos + 1 + length)?;
        labels.push(String::from_utf8_lossy(label).into_owned());
        pos = pos + 1 + length;
        if labels.len() > 32 {
            return None;
        }
    }
    Some((labels.join("."), after?))
}

/// TXT rdata: length-prefixed strings; an empty string is padding.
fn read_txt(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut strings = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let length = bytes[at] as usize;
        at += 1;
        if at + length > bytes.len() {
            break;
        }
        if length > 0 {
            strings.push(bytes[at..at + length].to_vec());
        }
        at += length;
    }
    strings
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real answer from the Google TV / "Smart Projector" on 192.168.1.51,
    /// captured on 2026-12-06 with a PTR query sent from source port 5353.
    /// The device's own identifiers — the instance id, and the `id=`, `cd=`,
    /// `bs=` and `rm=` TXT fields — are replaced by zeros; the DNS structure,
    /// the port and the advertised `fn=Smart Projector` are the capture's.
    const SMART_PROJECTOR: &[u8] = include_bytes!("../tests/data/googlecast-ptr.bin");

    #[test]
    fn a_googlecast_answer_becomes_a_receiver() {
        let message = parse_message(SMART_PROJECTOR).expect("a captured mDNS response");
        let mut cache = Cache::default();
        cache.insert(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 51)), &message);
        assert_eq!(
            cache.found(CAST_SERVICE),
            vec![FoundCast {
                name: "Smart Projector".to_string(),
                address: "192.168.1.51".to_string(),
                port: 8009,
            }]
        );
    }

    #[test]
    fn only_responses_are_read_and_damage_never_panics() {
        let query_bytes = query(7, &[(CAST_SERVICE.to_string(), TYPE_PTR)]);
        assert!(
            parse_message(&query_bytes).is_none(),
            "our own query has no answer in it"
        );
        assert!(parse_message(&[]).is_none());
        assert!(parse_message(&SMART_PROJECTOR[..20]).is_none());
        assert!(parse_message(&[0xff; 40]).is_none());
        let mut corrupt = SMART_PROJECTOR.to_vec();
        corrupt[30] = 0xff;
        let _ = parse_message(&corrupt);
    }

    #[test]
    fn a_query_is_a_ptr_question_for_the_service() {
        let bytes = query(0x1234, &[(CAST_SERVICE.to_string(), TYPE_PTR)]);
        assert_eq!(&bytes[..2], &0x1234u16.to_be_bytes());
        assert_eq!(&bytes[4..6], &1u16.to_be_bytes(), "one question");
        assert!(bytes.ends_with(&[12, 0, 1]), "PTR, class IN");
        assert!(bytes
            .windows(11)
            .any(|window| window == b"_googlecast".as_slice()));
    }

    #[test]
    fn an_instance_without_srv_txt_or_a_is_asked_again() {
        let message = parse_message(SMART_PROJECTOR).unwrap();
        let mut cache = Cache::default();
        cache.insert(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 51)), &message);
        assert!(cache.questions(CAST_SERVICE).is_empty());

        // Only the PTR: the follow-up questions are what the browser would
        // send next, and none of them is the PTR itself.
        let mut partial = Cache::default();
        let only_ptr = Message {
            records: message
                .records
                .iter()
                .filter(|record| record.rtype == TYPE_PTR && matches!(record.data, RData::Ptr(_)))
                .cloned()
                .collect(),
        };
        partial.insert(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 51)), &only_ptr);
        assert!(partial.found(CAST_SERVICE).is_empty());
        let questions = partial.questions(CAST_SERVICE);
        assert!(questions.iter().any(|(_, qtype)| *qtype == TYPE_SRV));
        assert!(questions.iter().any(|(_, qtype)| *qtype == TYPE_TXT));
    }

    #[test]
    fn a_txt_friendly_name_wins_and_the_instance_label_is_the_fallback() {
        let txt = vec![b"id=abc".to_vec(), b"fn=Living Room".to_vec()];
        assert_eq!(
            friendly_name(Some(&txt), "abc._googlecast._tcp.local"),
            "Living Room"
        );
        assert_eq!(
            friendly_name(None, "C045RGN-abc._googlecast._tcp.local"),
            "C045RGN-abc"
        );
        assert_eq!(
            friendly_name(Some(&vec![b"fn=".to_vec()]), "abc._googlecast._tcp.local"),
            "abc"
        );
    }
}
