//! Sharing the players' view: the panel's state, its targets, and the truth
//! about whether anything is being shared.
//!
//! This module is window-free on purpose. It owns what the Share panel knows
//! and what it offers; the shell enumerates outputs, starts the players'
//! window, spawns the casting process and writes a compositor's config. The
//! one thing that must never be a remembered bool lives here too: whether a
//! share is live is reported by the shell from the window handle and the
//! child process, and [`ShareState::is_sharing`] reads only that report.

pub mod cast;
pub mod policy;
pub mod preferences;
pub mod rule;

pub use cast::{
    parse_discovery, validate_address, AddressError, CastKind, CastTarget, DiscoveryError,
};
pub use policy::{share_policy, Compositor, Placement, Platform, SharePolicy};
pub use preferences::{load_preferences, preferences_path, save_preferences, SharePreferences};
pub use rule::{apply_rule, rule_block, rule_style, RuleEdit, RuleError, RuleStyle};

use serde::{Deserialize, Serialize};

/// The two destinations the Share panel offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ShareTab {
    /// The players' window on a screen this machine controls.
    #[default]
    Screen,
    /// A Chromecast or AirPlay receiver on the network.
    Chromecast,
}

impl ShareTab {
    pub fn label(self) -> &'static str {
        match self {
            ShareTab::Screen => pw_i18n::t("share.tab.screen"),
            ShareTab::Chromecast => pw_i18n::t("share.tab.chromecast"),
        }
    }
}

/// Which kind of share is live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareKind {
    Screen,
    Cast,
}

impl ShareKind {
    pub fn label(self) -> &'static str {
        match self {
            ShareKind::Screen => pw_i18n::t("share.kind.screen"),
            ShareKind::Cast => pw_i18n::t("share.kind.cast"),
        }
    }
}

/// A screen the Screen tab can offer.
///
/// `id` is the compositor's output name on niri and Hyprland, and the display
/// id as text on Windows and X11, where the window manager honours
/// `display_id`. `label` is what the DM reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenTarget {
    pub id: String,
    pub label: String,
}

impl ScreenTarget {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

/// The state of the Chromecast tab's background search.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Discovery {
    /// Nothing has been asked for yet.
    #[default]
    NotStarted,
    /// `planeweaver-cast --discover` is running.
    Searching,
    /// The tool answered with at least one receiver.
    Found(Vec<CastTarget>),
    /// The tool answered with an empty array. On a network that blocks
    /// mDNS/SSDP this is the normal state, not an error.
    Empty,
    /// The tool could not run or its output was not the agreed array.
    Failed(String),
}

impl Discovery {
    pub fn receivers(&self) -> &[CastTarget] {
        match self {
            Discovery::Found(receivers) => receivers,
            _ => &[],
        }
    }

    pub fn is_searching(&self) -> bool {
        matches!(self, Discovery::Searching)
    }

    /// One line for the panel. A failure is explained, never raised as a
    /// dialog: discovery is optional on the networks this runs on.
    pub fn summary(&self) -> String {
        match self {
            Discovery::NotStarted => pw_i18n::t("share.discovery.not_started").to_string(),
            Discovery::Searching => pw_i18n::t("share.discovery.searching").to_string(),
            Discovery::Found(receivers) => pw_i18n::t_args(
                "share.discovery.found",
                &[("count", &receivers.len().to_string())],
            ),
            Discovery::Empty => pw_i18n::t("share.discovery.empty").to_string(),
            Discovery::Failed(error) => {
                pw_i18n::t_args("share.discovery.failed", &[("error", error)])
            }
        }
    }
}

/// What stopped, when a live share disappears because its window closed or
/// its child process exited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareEnded {
    Screen,
    Cast,
}

/// Everything the Share panel knows.
///
/// The panel's open flag and chosen tab are application state; the live
/// truth is `screen_alive` and `cast_alive`, which only the shell may set,
/// from the window handle and the child process.
#[derive(Debug, Clone)]
pub struct ShareState {
    /// Whether the Share panel is showing.
    pub open: bool,
    /// The tab that was last used, restored from preferences at startup.
    pub tab: ShareTab,
    /// What this platform does about placement. One value, computed once.
    pub policy: SharePolicy,
    /// The screens the Screen tab may list, in the platform's order.
    pub screens: Vec<ScreenTarget>,
    /// Why the screen list is empty, when that needs a sentence.
    pub screens_note: Option<String>,
    /// The Chromecast tab's last search.
    pub discovery: Discovery,
    /// The address field's text.
    pub cast_address: String,
    /// Addresses that have worked before, most recent first.
    pub recent_addresses: Vec<String>,
    /// A sentence the panel shows about the last action.
    pub notice: Option<String>,
    /// The kind of share the shell last observed. Derived from liveness.
    pub active: Option<ShareKind>,
    /// Whether the players' window exists. Reported by the shell.
    pub screen_alive: bool,
    /// Whether the casting child process is still alive. Reported by the
    /// shell from `Child::try_wait`.
    pub cast_alive: bool,
    /// A stop the shell asked for, so an exit is not reported as a fault.
    pub stopping_cast: bool,
}

impl Default for ShareState {
    fn default() -> Self {
        let platform = Platform::Wayland(Compositor::Other("unknown".to_string()));
        Self {
            open: false,
            tab: ShareTab::Screen,
            policy: share_policy(&platform),
            screens: Vec::new(),
            screens_note: None,
            discovery: Discovery::NotStarted,
            cast_address: String::new(),
            recent_addresses: Vec::new(),
            notice: None,
            active: None,
            screen_alive: false,
            cast_alive: false,
            stopping_cast: false,
        }
    }
}

impl ShareState {
    /// Whether a share is live **right now**.
    ///
    /// Exactly the players' window existing, or the casting child still
    /// being alive. Nothing else may make this true, which is why the two
    /// fields are reports rather than requests.
    pub fn is_sharing(&self) -> bool {
        self.screen_alive || self.cast_alive
    }

    /// The label the Share control carries.
    pub fn button_label(&self) -> &'static str {
        if self.is_sharing() {
            pw_i18n::t("share.button.stop")
        } else {
            pw_i18n::t("share.button.share")
        }
    }

    /// Which share is live. A screen wins when both somehow are, because
    /// there is one share at a time and the window is the first one seen.
    pub fn sharing_kind(&self) -> Option<ShareKind> {
        if self.screen_alive {
            Some(ShareKind::Screen)
        } else if self.cast_alive {
            Some(ShareKind::Cast)
        } else {
            None
        }
    }

    /// Report what the shell sees.
    ///
    /// Returns the share that ended, the first time a live share becomes
    /// dead. A share that was already dead reports nothing, so a render
    /// loop cannot repeat a notice every frame.
    pub fn observe(&mut self, screen_alive: bool, cast_alive: bool) -> Option<ShareEnded> {
        let was = self.sharing_kind();
        self.screen_alive = screen_alive;
        self.cast_alive = cast_alive;
        self.active = self.sharing_kind();
        match (was, screen_alive, cast_alive) {
            (Some(ShareKind::Screen), false, _) => Some(ShareEnded::Screen),
            (Some(ShareKind::Cast), _, false) => Some(ShareEnded::Cast),
            _ => None,
        }
    }

    /// Remember the tab and return whether preferences must be written.
    pub fn set_tab(&mut self, tab: ShareTab) -> bool {
        if self.tab == tab {
            return false;
        }
        self.tab = tab;
        true
    }

    /// Add an address that worked, most recent first, without duplicates.
    pub fn remember_address(&mut self, address: &str) -> bool {
        let address = address.trim();
        if address.is_empty() {
            return false;
        }
        let before = self.recent_addresses.clone();
        self.recent_addresses.retain(|seen| seen != address);
        self.recent_addresses.insert(0, address.to_string());
        self.recent_addresses.truncate(6);
        self.recent_addresses != before
    }

    /// Install the platform's policy and its screen list.
    pub fn configure(
        &mut self,
        policy: SharePolicy,
        screens: Vec<ScreenTarget>,
        note: Option<String>,
    ) {
        self.policy = policy;
        self.screens = screens;
        self.screens_note = note;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_follows_the_live_window_not_a_request() {
        let mut share = ShareState::default();
        assert_eq!(share.button_label(), "Share");
        assert!(!share.is_sharing());

        // A window exists: the control says so.
        assert_eq!(share.observe(true, false), None);
        assert!(share.is_sharing());
        assert_eq!(share.button_label(), "Stop sharing");
        assert_eq!(share.sharing_kind(), Some(ShareKind::Screen));

        // The window goes away on its own; nothing told the flag to stop.
        assert_eq!(share.observe(false, false), Some(ShareEnded::Screen));
        assert!(!share.is_sharing());
        assert_eq!(share.button_label(), "Share");
        assert_eq!(share.active, None);
        // Repeating the observation does not repeat the notice.
        assert_eq!(share.observe(false, false), None);
    }

    #[test]
    fn the_button_follows_a_child_process_dying_on_its_own() {
        let mut share = ShareState::default();
        share.observe(false, true);
        assert_eq!(share.button_label(), "Stop sharing");
        assert_eq!(share.sharing_kind(), Some(ShareKind::Cast));

        // The child exited by itself: `try_wait` returned a status, and the
        // shell reported no live child.
        assert_eq!(share.observe(false, false), Some(ShareEnded::Cast));
        assert_eq!(share.button_label(), "Share");
        assert!(!share.is_sharing());
    }

    #[test]
    fn a_share_that_was_never_live_cannot_show_stop_sharing() {
        let share = ShareState::default();
        assert_eq!(share.button_label(), "Share");
        assert!(!share.is_sharing());
    }

    #[test]
    fn an_address_is_remembered_once_at_the_front() {
        let mut share = ShareState::default();
        assert!(share.remember_address("192.168.1.51"));
        assert!(share.remember_address("192.168.1.60"));
        assert!(share.remember_address("192.168.1.51"));
        assert_eq!(
            share.recent_addresses,
            vec!["192.168.1.51".to_string(), "192.168.1.60".to_string()]
        );
        assert!(!share.remember_address("192.168.1.51"));
        assert!(!share.remember_address("  "));
    }
}
