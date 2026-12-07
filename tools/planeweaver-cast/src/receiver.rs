//! Choosing the receiver.
//!
//! # Discovery is not always possible
//!
//! Multicast can be blocked, and a DM who knows the address must be able to
//! use it, so an address is the primary way to name a receiver here. The
//! manual path never browses: it is `--cast 192.168.1.51` and nothing else.
//!
//! When discovery does run it uses two browsers at once:
//!
//! * `tvpipe`'s, which also knows AirPlay and asks from an ephemeral port as
//!   a legacy-unicast resolver;
//! * [`crate::mdns`]'s, which asks from mDNS's own port 5353 because Google
//!   Cast receivers on the network this was built for ignore the first kind.
//!
//! They run together, so a browse still costs one timeout. A receiver found
//! twice is listed once.
//!
//! The receiver model is `pw_cast`'s, not a second one: the application, the
//! test harness and this tool all mean the same thing by "a receiver".

use std::net::IpAddr;
use std::time::Duration;

use pw_cast::{Receiver, ReceiverKind};
use serde_json::{json, Value};

/// A receiver and how it was chosen.
#[derive(Debug, Clone)]
pub struct Selected {
    pub receiver: Receiver,
    /// `"address"` or `"discovered"`, for the report.
    pub how: &'static str,
}

/// Whether a target is an address rather than a discovered name.
///
/// `192.168.1.51`, `192.168.1.51:8009` and `[fe80::1]:8009` are addresses; a
/// name with a space or a letter that is not a hostname can never be one. A
/// bare IPv6 address parses as an address too.
pub fn looks_like_address(target: &str) -> bool {
    let target = target.trim();
    if target.parse::<IpAddr>().is_ok() {
        return true;
    }
    if let Some((host, port)) = target.rsplit_once(':') {
        let host = host.trim_start_matches('[').trim_end_matches(']');
        return host.parse::<IpAddr>().is_ok() && port.parse::<u16>().is_ok();
    }
    false
}

/// A receiver at a known address, without discovery.
pub fn by_address(target: &str) -> Result<Receiver, String> {
    if !looks_like_address(target) {
        return Err(format!(
            "{target:?} is not an address; give an address such as 192.168.1.51"
        ));
    }
    Receiver::at_address(target).map_err(|error| error.to_string())
}

/// Every receiver discovery can find, mapped onto the production model.
///
/// Both browsers run at the same time and share one timeout: tvpipe's (which
/// also sees AirPlay receivers) and the mDNS browse from port 5353 (which is
/// what a Google TV answers). A browse that fails contributes nothing as long
/// as the other one ran; only two failures are an error.
pub fn discover(timeout: Duration) -> Result<Vec<Receiver>, String> {
    let (pipe, lan) = std::thread::scope(|scope| {
        let pipe = scope.spawn(|| tvpipe::discover(timeout));
        let lan = scope.spawn(|| crate::mdns::browse_cast(timeout));
        (pipe.join(), lan.join())
    });
    let pipe = match pipe {
        Ok(Ok(devices)) => Ok(devices),
        Ok(Err(error)) => Err(format!("discovery failed: {error}")),
        Err(_) => Err("the tvpipe discovery thread panicked".to_string()),
    };
    let lan = match lan {
        Ok(found) => found,
        Err(_) => Err("the mDNS browse thread panicked".to_string()),
    };

    let mut found: Vec<Receiver> = Vec::new();
    if let Ok(devices) = &pipe {
        for device in devices {
            if let Ok((receiver, _)) = map_device(device) {
                keep_unless_duplicate(&mut found, receiver);
            }
        }
    }
    if let Ok(receivers) = &lan {
        for cast in receivers {
            keep_unless_duplicate(
                &mut found,
                Receiver {
                    id: format!("{}@{}", cast.name, cast.address),
                    name: cast.name.clone(),
                    kind: ReceiverKind::Cast,
                    address: cast.address.clone(),
                    paired: false,
                },
            );
        }
    }

    match (pipe, lan) {
        (Err(pipe), Err(lan)) => Err(format!("{pipe}; {lan}")),
        _ => Ok(found),
    }
}

/// Add `receiver` unless its address is already listed.
///
/// When both browsers see one television, the Cast answer wins: Cast
/// Streaming is the transport this tool exists to prove, and a discovered
/// AirPlay record for the same address must not hide it.
fn keep_unless_duplicate(found: &mut Vec<Receiver>, receiver: Receiver) {
    match found
        .iter()
        .position(|seen| seen.address.eq_ignore_ascii_case(&receiver.address))
    {
        Some(index) if receiver.kind == ReceiverKind::Cast => found[index] = receiver,
        Some(_) => {}
        None => found.push(receiver),
    }
}

/// The discovery result as the desktop Share panel reads it.
///
/// This shape is a contract, not a debug dump: one JSON array, each element
/// `{"name": ..., "address": ..., "kind": "cast" | "airplay"}`. An empty
/// browse is `[]`, never `null`. The panel calls
/// `planeweaver-cast --discover --json` and depends on exactly this.
pub fn discovery_json(receivers: &[Receiver]) -> String {
    let list: Vec<Value> = receivers
        .iter()
        .filter_map(|receiver| {
            let kind = match receiver.kind {
                ReceiverKind::Cast => "cast",
                ReceiverKind::AirPlay => "airplay",
                // A browser preview is not a network receiver and is never
                // discovered; leaving it out keeps the contract exact.
                ReceiverKind::Browser => return None,
            };
            Some(json!({
                "name": receiver.name,
                "address": receiver.address,
                "kind": kind,
            }))
        })
        .collect();
    serde_json::to_string(&list).expect("discovery receivers are serialisable")
}

/// Resolve `--cast`. An address never browses; a name is looked up.
pub fn resolve(target: &str, timeout: Duration) -> Result<Selected, String> {
    if looks_like_address(target) {
        return Ok(Selected {
            receiver: by_address(target)?,
            how: "address",
        });
    }

    let devices = discover(timeout)?;
    let found = devices
        .iter()
        .find(|device| device.name.eq_ignore_ascii_case(target))
        .or_else(|| {
            // A name the user typed with different spacing is still the same
            // device; a wrong name is not.
            devices
                .iter()
                .find(|device| device.name.trim().eq_ignore_ascii_case(target.trim()))
        });
    let Some(receiver) = found else {
        let names = devices
            .iter()
            .map(|device| device.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let seen = if names.is_empty() {
            "discovery found nothing (multicast may be blocked)".to_string()
        } else {
            format!("discovery found: {names}")
        };
        return Err(format!(
            "no receiver named {target:?}; {seen}. Give its address instead, \
             for example --cast 192.168.1.51"
        ));
    };
    Ok(Selected {
        receiver: receiver.clone(),
        how: "discovered",
    })
}

/// Map a discovered device onto the production model.
///
/// A television that offers both is Cast: that is the transport this tool
/// exists to prove. AirPlay is used only when it is the only service that
/// mirrors, and it travels the same `tvpipe` path, so it works without a
/// second code path.
fn map_device(device: &tvpipe::Device) -> Result<(Receiver, ReceiverKind), String> {
    let cast_video = device.cast.as_ref().filter(|cast| cast.video);
    let airplay_mirroring = device.airplay.as_ref().filter(|airplay| airplay.mirroring);

    let (kind, address) = if let Some(cast) = cast_video {
        (ReceiverKind::Cast, cast.endpoint.address.clone())
    } else if let Some(airplay) = airplay_mirroring {
        (ReceiverKind::AirPlay, airplay.endpoint.address.clone())
    } else if let Some(cast) = device.cast.as_ref() {
        // A Cast receiver that only loads a URL. Let it fail loudly at
        // connect time rather than pretending it can mirror.
        (ReceiverKind::Cast, cast.endpoint.address.clone())
    } else if let Some(airplay) = device.airplay.as_ref() {
        (ReceiverKind::AirPlay, airplay.endpoint.address.clone())
    } else {
        return Err(format!(
            "{} advertises neither Cast nor AirPlay",
            device.name
        ));
    };

    let receiver = Receiver {
        id: format!("{}@{address}", device.name),
        name: device.name.clone(),
        kind,
        address,
        paired: device.paired().unwrap_or(false),
    };
    Ok((receiver, kind))
}

/// A one-line label for a receiver, for progress output.
pub fn label(receiver: &Receiver) -> String {
    format!(
        "{name} at {address} ({kind:?})",
        name = receiver.name,
        address = receiver.address,
        kind = receiver.kind
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_recognised_without_discovery() {
        assert!(looks_like_address("192.168.1.51"));
        assert!(looks_like_address("192.168.1.51:8009"));
        assert!(looks_like_address("[fe80::1]:8009"));
        assert!(looks_like_address("::1"));
        assert!(!looks_like_address("Living Room TV"));
        assert!(!looks_like_address("192.168.1.51:not-a-port"));
        assert!(!looks_like_address(""));
    }

    #[test]
    fn a_receiver_by_address_is_a_cast_receiver_with_that_address() {
        let receiver = by_address("192.168.1.51").unwrap();
        assert_eq!(receiver.address, "192.168.1.51");
        assert_eq!(receiver.name, "192.168.1.51");
        assert_eq!(receiver.kind, ReceiverKind::Cast);
        // The name is an address, which is how the application tells a typed
        // address from a discovered name.
        assert!(receiver.is_address());
    }

    #[test]
    fn a_name_is_not_accepted_as_an_address() {
        assert!(by_address("Living Room").is_err());
    }

    #[test]
    fn one_television_is_listed_once_and_cast_wins() {
        let mut found = Vec::new();
        keep_unless_duplicate(
            &mut found,
            Receiver {
                id: "Smart Projector@192.168.1.51".into(),
                name: "Smart Projector".into(),
                kind: ReceiverKind::AirPlay,
                address: "192.168.1.51".into(),
                paired: false,
            },
        );
        keep_unless_duplicate(
            &mut found,
            Receiver {
                id: "Smart Projector@192.168.1.51".into(),
                name: "Smart Projector".into(),
                kind: ReceiverKind::Cast,
                address: "192.168.1.51".into(),
                paired: false,
            },
        );
        keep_unless_duplicate(
            &mut found,
            Receiver {
                id: "Salón@192.168.1.12".into(),
                name: "Salón".into(),
                kind: ReceiverKind::Cast,
                address: "192.168.1.12".into(),
                paired: false,
            },
        );
        assert_eq!(found.len(), 2, "one row per address");
        assert_eq!(found[0].kind, ReceiverKind::Cast, "Cast hides AirPlay");
        assert_eq!(found[1].name, "Salón");
    }

    #[test]
    fn discovery_json_is_the_share_panel_shape_and_empty_is_an_array() {
        let found = vec![
            Receiver {
                id: "Living Room@192.168.1.51".into(),
                name: "Living Room".into(),
                kind: ReceiverKind::Cast,
                address: "192.168.1.51".into(),
                paired: false,
            },
            Receiver {
                id: "Apple TV@192.168.1.60".into(),
                name: "Apple TV".into(),
                kind: ReceiverKind::AirPlay,
                address: "192.168.1.60".into(),
                paired: true,
            },
            Receiver {
                id: "preview".into(),
                name: "Preview".into(),
                kind: ReceiverKind::Browser,
                address: "127.0.0.1:0".into(),
                paired: false,
            },
        ];
        let parsed: Value = serde_json::from_str(&discovery_json(&found)).unwrap();
        assert_eq!(
            parsed,
            json!([
                {"name": "Living Room", "address": "192.168.1.51", "kind": "cast"},
                {"name": "Apple TV", "address": "192.168.1.60", "kind": "airplay"},
            ])
        );

        let empty: Value = serde_json::from_str(&discovery_json(&[])).unwrap();
        assert_eq!(empty, json!([]));
    }
}
