//! The Chromecast tab's targets: what `planeweaver-cast --discover --json`
//! prints, and what an address typed by hand means.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::IpAddr;

/// The receiver protocol a target speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CastKind {
    Cast,
    AirPlay,
}

impl CastKind {
    pub fn label(self) -> &'static str {
        match self {
            CastKind::Cast => "Cast",
            CastKind::AirPlay => "AirPlay",
        }
    }
}

/// One receiver the Chromecast tab can reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastTarget {
    pub name: String,
    pub address: String,
    pub kind: CastKind,
}

impl CastTarget {
    pub fn new(name: impl Into<String>, address: impl Into<String>, kind: CastKind) -> Self {
        Self {
            name: name.into(),
            address: address.into(),
            kind,
        }
    }

    /// A receiver named by the address that has worked before.
    ///
    /// There is no discovery name for it; the address is the name, which is
    /// also how `planeweaver-cast` treats a typed address.
    pub fn at_address(address: &str) -> Self {
        Self::new(address, address, CastKind::Cast)
    }

    pub fn label(&self) -> String {
        format!("{}  ·  {} ({})", self.name, self.address, self.kind.label())
    }
}

/// Why the tool's output could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryError {
    EmptyOutput,
    NotJson(String),
    NotAnArray,
    Element { index: usize, reason: String },
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiscoveryError::EmptyOutput => {
                f.write_str(pw_i18n::t("share.cast.error.discovery_empty"))
            }
            DiscoveryError::NotJson(error) => f.write_str(&pw_i18n::t_args(
                "share.cast.error.discovery_json",
                &[("error", error)],
            )),
            DiscoveryError::NotAnArray => {
                f.write_str(pw_i18n::t("share.cast.error.discovery_shape"))
            }
            DiscoveryError::Element { index, reason } => f.write_str(&pw_i18n::t_args(
                "share.cast.error.discovery_element",
                &[("index", &index.to_string()), ("reason", reason)],
            )),
        }
    }
}

/// Read the one JSON array `planeweaver-cast --discover --json` prints.
///
/// An empty array is `Ok(vec![])`: on a network that blocks multicast it is
/// the normal answer, not a failure. Anything else that is not exactly the
/// agreed shape is a [`DiscoveryError`] the panel explains without a dialog.
pub fn parse_discovery(body: &str) -> Result<Vec<CastTarget>, DiscoveryError> {
    let body = body.trim();
    if body.is_empty() {
        return Err(DiscoveryError::EmptyOutput);
    }
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|error| DiscoveryError::NotJson(error.to_string()))?;
    let array = value.as_array().ok_or(DiscoveryError::NotAnArray)?;
    let mut targets = Vec::with_capacity(array.len());
    for (index, element) in array.iter().enumerate() {
        let object = element.as_object().ok_or_else(|| DiscoveryError::Element {
            index,
            reason: pw_i18n::t("share.cast.reason.not_object").to_string(),
        })?;
        let name = object
            .get("name")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| DiscoveryError::Element {
                index,
                reason: pw_i18n::t("share.cast.reason.no_name").to_string(),
            })?;
        let address = object
            .get("address")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|address| !address.is_empty())
            .ok_or_else(|| DiscoveryError::Element {
                index,
                reason: pw_i18n::t("share.cast.reason.no_address").to_string(),
            })?;
        let kind = match object.get("kind").and_then(|value| value.as_str()) {
            Some("cast") => CastKind::Cast,
            Some("airplay") => CastKind::AirPlay,
            Some(other) => {
                return Err(DiscoveryError::Element {
                    index,
                    reason: pw_i18n::t_args(
                        "share.cast.reason.bad_kind",
                        &[("value", &format!("{other:?}"))],
                    ),
                })
            }
            None => {
                return Err(DiscoveryError::Element {
                    index,
                    reason: pw_i18n::t("share.cast.reason.no_kind").to_string(),
                })
            }
        };
        targets.push(CastTarget::new(name, address, kind));
    }
    Ok(targets)
}

/// Why a typed address is not usable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressError {
    Empty,
    NotAnAddress,
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            AddressError::Empty => pw_i18n::t("share.cast.error.empty_address"),
            AddressError::NotAnAddress => pw_i18n::t("share.cast.error.not_address"),
        })
    }
}

/// Whether a target is an address rather than a discovered name.
///
/// The same rule `planeweaver-cast` uses: an IPv4/IPv6 literal, optionally
/// with a port. A discovered name is not an address, even when it contains
/// digits.
fn looks_like_address(target: &str) -> bool {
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

/// Check an address typed into the Chromecast tab.
///
/// The returned value is the trimmed address, ready for `--cast`.
pub fn validate_address(value: &str) -> Result<String, AddressError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AddressError::Empty);
    }
    if looks_like_address(value) {
        Ok(value.to_string())
    } else {
        Err(AddressError::NotAnAddress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_reads_the_agreed_array() {
        let body = r#"[
            {"name":"Living Room","address":"192.168.1.51","kind":"cast"},
            {"name":"Apple TV","address":"192.168.1.60","kind":"airplay"}
        ]"#;
        let found = parse_discovery(body).expect("the agreed shape");
        assert_eq!(
            found,
            vec![
                CastTarget::new("Living Room", "192.168.1.51", CastKind::Cast),
                CastTarget::new("Apple TV", "192.168.1.60", CastKind::AirPlay),
            ]
        );
    }

    #[test]
    fn an_empty_array_is_the_normal_empty_result() {
        assert_eq!(parse_discovery("[]"), Ok(Vec::new()));
        assert_eq!(parse_discovery("  [ ]  \n"), Ok(Vec::new()));
    }

    #[test]
    fn what_the_sender_finds_on_this_network_reads_as_the_panel_list() {
        // The exact shape `planeweaver-cast --discover --json` printed for
        // the Google TV and the Chromecast on the maintainer's LAN.
        let body = r#"[{"name":"Smart Projector","address":"192.168.1.51","kind":"cast"},{"name":"Salón","address":"192.168.1.12","kind":"cast"}]"#;
        let found = parse_discovery(body).expect("the sender's discovery output");
        assert_eq!(
            found,
            vec![
                CastTarget::new("Smart Projector", "192.168.1.51", CastKind::Cast),
                CastTarget::new("Salón", "192.168.1.12", CastKind::Cast),
            ]
        );
        assert_eq!(found[0].label(), "Smart Projector  ·  192.168.1.51 (Cast)");
    }

    #[test]
    fn malformed_discovery_is_explained_not_raised() {
        assert_eq!(parse_discovery(""), Err(DiscoveryError::EmptyOutput));
        assert_eq!(parse_discovery("   "), Err(DiscoveryError::EmptyOutput));
        assert!(matches!(
            parse_discovery("not json"),
            Err(DiscoveryError::NotJson(_))
        ));
        assert_eq!(parse_discovery("{}"), Err(DiscoveryError::NotAnArray));
        assert_eq!(parse_discovery("null"), Err(DiscoveryError::NotAnArray));
        assert!(matches!(
            parse_discovery(r#"[{"name":"x"}]"#),
            Err(DiscoveryError::Element { index: 0, .. })
        ));
        assert!(matches!(
            parse_discovery(r#"[{"name":"x","address":"1.2.3.4","kind":"dlna"}]"#),
            Err(DiscoveryError::Element { index: 0, .. })
        ));
        // Extra fields a newer tool may add are ignored, not fatal.
        let found =
            parse_discovery(r#"[{"name":"x","address":"1.2.3.4","kind":"cast","paired":false}]"#)
                .expect("extra fields are harmless");
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn an_address_is_validated_before_the_tool_is_asked() {
        assert_eq!(
            validate_address(" 192.168.1.51 "),
            Ok("192.168.1.51".to_string())
        );
        assert_eq!(
            validate_address("192.168.1.51:8009"),
            Ok("192.168.1.51:8009".to_string())
        );
        assert_eq!(validate_address("::1"), Ok("::1".to_string()));
        assert_eq!(
            validate_address("[fe80::1]:8009"),
            Ok("[fe80::1]:8009".to_string())
        );
        assert_eq!(validate_address(""), Err(AddressError::Empty));
        assert_eq!(validate_address("   "), Err(AddressError::Empty));
        assert_eq!(
            validate_address("Living Room TV"),
            Err(AddressError::NotAnAddress)
        );
        assert_eq!(
            validate_address("192.168.1.51:not-a-port"),
            Err(AddressError::NotAnAddress)
        );
        assert_eq!(
            validate_address("999.1.1.1"),
            Err(AddressError::NotAnAddress)
        );
    }

    #[test]
    fn the_error_sentences_say_what_to_do() {
        assert!(AddressError::Empty.to_string().contains("address"));
        assert!(DiscoveryError::NotAnArray.to_string().contains("array"));
    }
}
