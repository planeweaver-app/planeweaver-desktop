//! Sharing the players' view: the picker's state, its destinations, and the
//! truth about whether anything is being shared.
//!
//! This module is window-free on purpose. It owns what the Share picker knows
//! and what it offers; the shell enumerates outputs, starts the players'
//! window and spawns the casting process. The one thing that must never be a
//! remembered bool lives here too: whether a share is live is reported by the
//! shell from the window handle and the child process, and
//! [`ShareState::is_sharing`] reads only that report.

pub mod cast;
pub mod policy;
pub mod preferences;

pub use cast::{
    parse_discovery, validate_address, AddressError, CastKind, CastTarget, DiscoveryError,
};
pub use policy::{share_policy, Compositor, Placement, Platform, SharePolicy};
pub use preferences::{load_preferences, preferences_path, save_preferences, SharePreferences};

/// One place the players' picture can go: a screen this machine controls, or
/// a receiver on the network.
///
/// The picker lists both in one place, so the DM never has to choose a tab
/// before choosing a destination. The value is also what the small per-user
/// preferences file remembers, which is why it is a product type here rather
/// than a row in the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareDestination {
    Screen(ScreenTarget),
    Cast(CastTarget),
}

impl ShareDestination {
    /// A stable identity for the row, used to match the remembered choice.
    pub fn key(&self) -> String {
        match self {
            ShareDestination::Screen(screen) => format!("screen:{}", screen.id),
            ShareDestination::Cast(target) => format!("cast:{}", target.address),
        }
    }

    /// The words on the row's first line.
    pub fn label(&self) -> &str {
        match self {
            ShareDestination::Screen(screen) => &screen.label,
            ShareDestination::Cast(target) => &target.name,
        }
    }

    /// What the destination is, on the row's second line.
    pub fn details(&self) -> String {
        match self {
            ShareDestination::Screen(screen) => {
                format!("{} · {}", pw_i18n::t("share.destination.screen"), screen.id)
            }
            ShareDestination::Cast(target) => {
                format!("{} · {}", target.kind.label(), target.address)
            }
        }
    }

    /// The icon the row leads with: a monitor or a cast.
    pub fn icon(&self) -> &'static str {
        match self {
            ShareDestination::Screen(_) => "icons/monitor.svg",
            ShareDestination::Cast(target) => match target.kind {
                CastKind::Cast => "icons/cast.svg",
                CastKind::AirPlay => "icons/airplay.svg",
            },
        }
    }

    /// Whether this destination is still among the ones the picker can reach.
    ///
    /// A remembered screen can be unplugged; the picker still shows it, in
    /// the Last used place, and says it is not connected instead of hiding
    /// the choice the DM keeps reaching for.
    pub fn is_available(&self, state: &ShareState) -> bool {
        match self {
            ShareDestination::Screen(screen) => {
                state.screens.iter().any(|seen| seen.id == screen.id)
            }
            // A receiver is named by its address, which still works when
            // discovery finds nothing on a network that blocks multicast.
            ShareDestination::Cast(_) => true,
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

/// A screen the picker can offer.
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

/// The state of the background receiver search.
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

    /// One line for the picker. A failure is explained, never raised as a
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

/// Everything the Share picker knows.
///
/// The picker's open flag and the remembered destination are application
/// state; the live truth is `screen_alive` and `cast_alive`, which only the
/// shell may set, from the window handle and the child process.
#[derive(Debug, Clone)]
pub struct ShareState {
    /// Whether the Share picker is showing.
    pub open: bool,
    /// The destination last used, restored from preferences at startup.
    pub last_destination: Option<ShareDestination>,
    /// What this platform does about placement. One value, computed once.
    pub policy: SharePolicy,
    /// The screens the picker may list, in the platform's order.
    pub screens: Vec<ScreenTarget>,
    /// Why the screen list is empty, when that needs a sentence.
    pub screens_note: Option<String>,
    /// The background receiver search.
    pub discovery: Discovery,
    /// The address field's text.
    pub cast_address: String,
    /// Addresses that have worked before, most recent first.
    pub recent_addresses: Vec<String>,
    /// A sentence the picker shows about the last action.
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
            last_destination: None,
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
    ///
    /// It opens the picker in both states; while a share is live the word
    /// says so, and the picker itself carries the stop action. That is the
    /// cast button's behaviour: one control, one picker, and switching a
    /// destination never needs a stop first.
    pub fn button_label(&self) -> &'static str {
        if self.is_sharing() {
            pw_i18n::t("share.button.live")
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

    /// Remember the destination and return whether preferences must be
    /// written.
    pub fn remember_destination(&mut self, destination: ShareDestination) -> bool {
        if self.last_destination.as_ref() == Some(&destination) {
            return false;
        }
        self.last_destination = Some(destination);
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

/// The picker's rows, in the order they are drawn.
///
/// The remembered destination comes first, under its own small heading, so
/// opening the picker puts the last choice where the eye and the pointer
/// already are. The rest of the screens and the receivers follow, each
/// grouped by what it is, and the remembered one is not repeated below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationList {
    pub last: Option<ShareDestination>,
    pub screens: Vec<ScreenTarget>,
    pub receivers: Vec<CastTarget>,
    /// Addresses that worked before and discovery does not list now.
    pub recent: Vec<CastTarget>,
}

/// Build the picker's rows from the state, without touching the network.
pub fn destination_list(state: &ShareState) -> DestinationList {
    let last = state.last_destination.clone();
    let last_screen = match &last {
        Some(ShareDestination::Screen(screen)) => Some(screen.id.as_str()),
        _ => None,
    };
    let last_cast = match &last {
        Some(ShareDestination::Cast(target)) => Some(target.address.as_str()),
        _ => None,
    };
    let screens = state
        .screens
        .iter()
        .filter(|screen| Some(screen.id.as_str()) != last_screen)
        .cloned()
        .collect();
    let receivers: Vec<CastTarget> = state
        .discovery
        .receivers()
        .iter()
        .filter(|target| Some(target.address.as_str()) != last_cast)
        .cloned()
        .collect();
    let mut recent = Vec::new();
    for address in &state.recent_addresses {
        if Some(address.as_str()) == last_cast {
            continue;
        }
        if state
            .discovery
            .receivers()
            .iter()
            .any(|target| &target.address == address)
        {
            continue;
        }
        if recent
            .iter()
            .any(|target: &CastTarget| &target.address == address)
        {
            continue;
        }
        recent.push(CastTarget::at_address(address));
    }
    DestinationList {
        last,
        screens,
        receivers,
        recent,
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
        assert_eq!(share.button_label(), "Sharing");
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
        assert_eq!(share.button_label(), "Sharing");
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

    #[test]
    fn the_picker_lists_screens_and_receivers_together_and_last_used_first() {
        let mut share = ShareState::default();
        share.configure(
            share_policy(&Platform::Wayland(Compositor::Niri)),
            vec![
                ScreenTarget::new("DP-3", "DP-3"),
                ScreenTarget::new("HDMI-A-1", "HDMI-A-1"),
            ],
            None,
        );
        share.discovery = Discovery::Found(vec![
            CastTarget::new("Smart Projector", "192.168.1.51", CastKind::Cast),
            CastTarget::new("Salón", "192.168.1.12", CastKind::Cast),
        ]);
        share.recent_addresses = vec!["192.168.1.51".to_string(), "192.168.1.60".to_string()];

        // With no last destination, every destination appears once.
        let all = destination_list(&share);
        assert_eq!(all.last, None);
        assert_eq!(all.screens.len(), 2);
        assert_eq!(all.receivers.len(), 2);
        assert_eq!(
            all.recent,
            vec![CastTarget::at_address("192.168.1.60")],
            "an address discovery already lists is not repeated"
        );

        // A remembered receiver comes first and is not repeated below.
        share.last_destination = Some(ShareDestination::Cast(CastTarget::new(
            "Smart Projector",
            "192.168.1.51",
            CastKind::Cast,
        )));
        let remembered = destination_list(&share);
        assert_eq!(
            remembered.last.as_ref().map(ShareDestination::label),
            Some("Smart Projector")
        );
        assert_eq!(remembered.screens.len(), 2, "screens are still listed");
        assert_eq!(remembered.receivers.len(), 1);
        assert_eq!(remembered.receivers[0].address, "192.168.1.12");
        assert_eq!(
            remembered.recent,
            vec![CastTarget::at_address("192.168.1.60")],
            "the remembered address is not repeated; the other saved one still is"
        );
    }

    #[test]
    fn the_remembered_screen_is_not_repeated_in_the_screen_list() {
        let mut share = ShareState::default();
        share.configure(
            share_policy(&Platform::Wayland(Compositor::Niri)),
            vec![
                ScreenTarget::new("DP-3", "DP-3"),
                ScreenTarget::new("HDMI-A-1", "HDMI-A-1"),
            ],
            None,
        );
        let destination = ShareDestination::Screen(ScreenTarget::new("HDMI-A-1", "HDMI-A-1"));
        assert!(share.remember_destination(destination.clone()));
        assert!(!share.remember_destination(destination.clone()));
        let list = destination_list(&share);
        assert_eq!(list.last, Some(destination));
        assert_eq!(list.screens.len(), 1);
        assert_eq!(list.screens[0].id, "DP-3");
    }

    #[test]
    fn an_unplugged_screen_stays_remembered_and_is_not_available() {
        let mut share = ShareState::default();
        share.configure(
            share_policy(&Platform::Windows),
            vec![ScreenTarget::new("1", "Display 1")],
            None,
        );
        let gone = ShareDestination::Screen(ScreenTarget::new("9", "Display 9"));
        share.remember_destination(gone.clone());
        assert!(!gone.is_available(&share));
        assert_eq!(destination_list(&share).last, Some(gone));
    }
}
