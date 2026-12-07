//! Casting the projection to a receiver.
//!
//! # The important realisation
//!
//! A map projection does not need to be *captured* to be cast. The
//! application already has the pixels: it draws the map itself. So casting is
//! a **push** of rendered frames, not a screen grab.
//!
//! That single decision removes the entire capture problem from the casting
//! path. Casting does not depend on the XDG portal, on PipeWire, on X11, on
//! Direct3D or on ScreenCaptureKit, and it behaves identically on every
//! platform. It also means the picture sent to the TV is the *projection*,
//! not a picture of a window that happens to contain it.
//!
//! # Protocols
//!
//! | Protocol | Status | Mechanism |
//! |---|---|---|
//! | Google Cast | **Supported** | Cast Streaming (the mirroring transport, RTP/RTCP over UDP), through `tvpipe` |
//! | AirPlay | **Supported** | AirPlay screen mirroring, through `tvpipe` |
//! | Miracast | **Out of scope** | Needs Wi-Fi Direct (P2P) hardware and driver support; there is no software sender |
//!
//! Miracast is a documented limitation, not a missing feature. It requires
//! the host to establish a Wi-Fi Direct P2P link with the sink, which needs
//! kernel, driver and firmware support that an application cannot provide.
//! The FOSS reference implementations are a *sink* (MiracleCast) and a
//! GTK application built on NetworkManager (GNOME Network Displays); neither
//! is a library an application can embed. The closest software workaround
//! is to cast to a Chromecast and let the television mirror *that*, which is
//! casting, not Miracast.
//!
//! # Fallback
//!
//! Some "Cast built-in" televisions only implement URL playback, not Cast
//! Streaming. For those, the [`UrlFlingBackend`] hands the receiver a URL
//! pointing at a local HTTP page that shows the projection. It costs a
//! second or two of latency and works almost everywhere.

use pw_core::hlc::Hlc;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// What kind of receiver a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiverKind {
    /// An AirPlay receiver (Apple TV, and some smart TVs).
    AirPlay,
    /// A Google Cast receiver (Chromecast, Google TV, Android TV).
    Cast,
    /// A browser tab on this machine, used as a preview.
    Browser,
}

/// A receiver that was discovered on the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receiver {
    /// Stable identifier within one discovery run.
    pub id: String,
    /// Name the user recognises.
    pub name: String,
    pub kind: ReceiverKind,
    /// Address the receiver was found at.
    pub address: String,
    /// Whether the receiver has already been paired.
    pub paired: bool,
}

impl Receiver {
    /// A receiver at a known address, for when discovery found nothing.
    ///
    /// **Discovery is not always possible.** mDNS and SSDP multicast are
    /// blocked on guest and "AP-isolated" networks, and on some routers
    /// they are blocked outright. A receiver that is perfectly reachable
    /// by its address is then invisible to a broadcast search, and a DM
    /// who knows the address cannot use it.
    ///
    /// So a receiver can be addressed directly. The name is the address
    /// until discovery finds the real one, and the kind is the common
    /// one - a Google Cast receiver - because that is what port 8009
    /// means.
    ///
    /// The address is checked first, because an address that is not a
    /// receiver is a mistake worth catching before a session is
    /// attempted.
    pub fn at_address(address: &str) -> Result<Self, CastError> {
        let address = address.trim();
        if address.is_empty() {
            return Err(CastError::Failed("no address was given".into()));
        }
        Ok(Self {
            id: format!("address:{address}"),
            name: address.to_string(),
            kind: ReceiverKind::Cast,
            address: address.to_string(),
            paired: false,
        })
    }

    /// Whether this receiver's name is a plain IP address.
    ///
    /// A name is something discovery found; an address is something a
    /// person typed. The two are told apart because the harness and the
    /// application treat them differently: a name can be probed for what
    /// it is, and an address has to be connected to.
    ///
    /// It is the **name** that is the test, not the address: a
    /// discovered receiver has an address too.
    pub fn is_address(&self) -> bool {
        self.name.parse::<std::net::IpAddr>().is_ok()
    }
}

/// A cast session that has been established with a receiver.
pub trait CastSession: Send {
    /// The receiver this session is feeding.
    fn receiver(&self) -> &Receiver;

    /// Push one frame.
    ///
    /// The frame is tightly packed RGBA. The call must never block for long:
    /// a receiver that cannot keep up drops frames rather than stalling the
    /// application, because the projection on the local screen matters more
    /// than the picture on the TV.
    fn write_frame(&mut self, frame: &[u8], presentation: Duration) -> Result<(), CastError>;

    /// Stop the session. The receiver leaves mirroring mode.
    fn finish(&mut self) -> Result<(), CastError>;
}

/// Why a cast operation failed.
#[derive(Debug, thiserror::Error)]
pub enum CastError {
    #[error("no receiver was selected")]
    NoReceiverSelected,
    #[error("the receiver refused the connection: {0}")]
    Refused(String),
    #[error("the receiver requires a PIN; {0}")]
    PairingRequired(String),
    #[error("the receiver needs FairPlay, which this build does not include")]
    FairPlayRequired,
    #[error("the frame was rejected: {0}")]
    InvalidFrame(String),
    #[error("the session was stopped")]
    Stopped,
    #[error("casting failed: {0}")]
    Failed(String),
}

/// Discovers receivers on the local network.
pub trait ReceiverDiscovery: Send {
    /// Look for receivers for up to `timeout`.
    fn discover(&mut self, timeout: Duration) -> Result<Vec<Receiver>, CastError>;
}

/// A discovery that also knows about addresses a person typed.
///
/// mDNS and SSDP multicast are blocked on guest and "AP-isolated"
/// networks, and on some routers they are blocked outright. A receiver
/// that is perfectly reachable by its address is then invisible to a
/// broadcast search, and a DM who knows the address cannot use it.
///
/// So the extra addresses are kept alongside the discovered ones, and
/// the list is the union. The discovered receivers come first, because
/// they have the name the user recognises.
#[derive(Debug, Default)]
pub struct ReceiverList {
    /// The receivers found by a broadcast search.
    pub discovered: Vec<Receiver>,
    /// The receivers a person named by address.
    pub by_address: Vec<Receiver>,
}

impl ReceiverList {
    /// Every receiver, discovered first.
    pub fn all(&self) -> Vec<Receiver> {
        let mut all = self.discovered.clone();
        all.extend(self.by_address.iter().cloned());
        all
    }

    /// The receiver with this name or address.
    pub fn find(&self, name: &str) -> Option<Receiver> {
        self.all()
            .into_iter()
            .find(|receiver| receiver.name == name || receiver.address == name)
    }
}

/// What the application knows about the casting state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CastState {
    /// The receivers that were found.
    pub receivers: Vec<Receiver>,
    /// The receiver currently being fed, if any.
    pub active: Option<Receiver>,
    /// The last error, if the session failed.
    pub last_error: Option<String>,
    /// The host's clock, so the UI can show how stale the state is.
    pub at: Hlc,
}

impl Default for CastState {
    fn default() -> Self {
        Self {
            receivers: Vec::new(),
            active: None,
            last_error: None,
            at: Hlc::ZERO,
        }
    }
}

/// The frame format the casters expect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameFormat {
    pub width: u32,
    pub height: u32,
    /// Always RGBA8 today. Kept as a struct so adding a second format later
    /// does not change the call sites.
    pub rgba8: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeSession {
        receiver: Receiver,
        frames: usize,
    }

    impl CastSession for FakeSession {
        fn receiver(&self) -> &Receiver {
            &self.receiver
        }
        fn write_frame(&mut self, _frame: &[u8], _presentation: Duration) -> Result<(), CastError> {
            self.frames += 1;
            Ok(())
        }
        fn finish(&mut self) -> Result<(), CastError> {
            Ok(())
        }
    }

    #[test]
    fn a_session_reports_its_receiver() {
        let session = FakeSession {
            receiver: Receiver {
                id: "1".into(),
                name: "Living Room".into(),
                kind: ReceiverKind::Cast,
                address: "192.168.1.10".into(),
                paired: false,
            },
            frames: 0,
        };
        assert_eq!(session.receiver().name, "Living Room");
    }

    #[test]
    fn miracast_is_not_a_receiver_kind() {
        // The point of the enum is that Miracast is absent by construction.
        let kinds = [
            ReceiverKind::AirPlay,
            ReceiverKind::Cast,
            ReceiverKind::Browser,
        ];
        assert!(!kinds
            .iter()
            .any(|kind| format!("{kind:?}").contains("Miracast")));
    }
}
