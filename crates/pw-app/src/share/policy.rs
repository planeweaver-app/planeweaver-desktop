//! What a platform can do about placing the players' window.
//!
//! This is one small value instead of `if`s scattered through the shell.
//! The shell detects the platform and probes a compositor's IPC; everything
//! that follows from that is a table lookup with a test per row.

/// What the session is running on, as far as sharing is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Platform {
    Windows,
    /// macOS: the window server honours a window's frame and display.
    MacOs,
    X11,
    Wayland(Compositor),
    /// A session this build cannot name; treated like a Wayland compositor
    /// with no placement IPC.
    Other(String),
}

/// The Wayland compositor, when it can change the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compositor {
    /// niri: outputs and live placement both exist through `niri msg`.
    Niri,
    /// Hyprland: `hyprctl monitors -j` lists outputs when it answers.
    /// `outputs` is the honest result of that probe. Hyprland has no live
    /// placement path in this build, so the compositor decides where the
    /// window opens.
    Hyprland { outputs: bool },
    /// GNOME, KDE, Sway or anything else.
    Other(String),
}

impl Compositor {
    pub fn name(&self) -> String {
        match self {
            Compositor::Niri => "niri".to_string(),
            Compositor::Hyprland { .. } => "Hyprland".to_string(),
            Compositor::Other(name) => name.clone(),
        }
    }
}

/// How a chosen screen can be honoured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// The window manager honours `display_id` and window bounds.
    DisplayId,
    /// A compositor IPC moves the window live and reads the result back.
    LiveIpc,
    /// No placement at all: the compositor decides where the window opens.
    CompositorDecides,
}

/// The one policy value the Share picker reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharePolicy {
    pub placement: Placement,
    /// Whether the picker may list outputs.
    pub lists_screens: bool,
}

impl SharePolicy {
    /// Whether the picker must explain that the compositor decides,
    /// instead of showing a list.
    pub fn explains_compositor(self) -> bool {
        !self.lists_screens && self.placement == Placement::CompositorDecides
    }

    /// Whether choosing a screen here can do anything beyond opening the
    /// window where the compositor decides.
    pub fn can_choose_live(self) -> bool {
        matches!(self.placement, Placement::DisplayId | Placement::LiveIpc)
    }

    /// Whether a listed screen cannot be honoured, so the picker must say so.
    pub fn lists_but_cannot_place(self) -> bool {
        self.lists_screens && self.placement == Placement::CompositorDecides
    }
}

/// The table. One row per platform this product runs on.
pub fn share_policy(platform: &Platform) -> SharePolicy {
    match platform {
        // A window manager that puts a window where it is told: the output is
        // a display id, and listing the displays is useful.
        Platform::Windows | Platform::X11 | Platform::MacOs => SharePolicy {
            placement: Placement::DisplayId,
            lists_screens: true,
        },
        Platform::Wayland(Compositor::Niri) => SharePolicy {
            placement: Placement::LiveIpc,
            lists_screens: true,
        },
        // Hyprland's own IPC lists monitors honestly, but this build has no
        // live move and writes no compositor rule: the window opens where
        // Hyprland puts it. The list is still worth showing, the picker says
        // a row cannot pin the window, and pressing a row takes the auto
        // path with the auto notice rather than claiming it moved there.
        Platform::Wayland(Compositor::Hyprland { outputs }) => SharePolicy {
            placement: Placement::CompositorDecides,
            lists_screens: *outputs,
        },
        // GNOME, KDE, Sway and everything else: no placement, no list, no
        // pretending.
        Platform::Wayland(Compositor::Other(_)) => SharePolicy {
            placement: Placement::CompositorDecides,
            lists_screens: false,
        },
        Platform::Other(_) => SharePolicy {
            placement: Placement::CompositorDecides,
            lists_screens: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(platform: Platform) -> (Placement, bool) {
        let policy = share_policy(&platform);
        (policy.placement, policy.lists_screens)
    }

    #[test]
    fn the_policy_table_covers_every_platform() {
        // Windows and X11: display_id is honoured, so the picker lists.
        assert_eq!(row(Platform::Windows), (Placement::DisplayId, true));
        assert_eq!(row(Platform::X11), (Placement::DisplayId, true));
        assert_eq!(row(Platform::MacOs), (Placement::DisplayId, true));

        // Wayland with no placement IPC: no list, no rule, an explanation.
        for name in ["GNOME", "KDE", "Sway", "weston", "unknown"] {
            let platform = Platform::Wayland(Compositor::Other(name.to_string()));
            assert_eq!(
                row(platform),
                (Placement::CompositorDecides, false),
                "{name} has no placement IPC"
            );
        }
        assert_eq!(
            row(Platform::Other("unknown session".into())),
            (Placement::CompositorDecides, false)
        );

        // niri: live IPC placement and the output list.
        assert_eq!(
            row(Platform::Wayland(Compositor::Niri)),
            (Placement::LiveIpc, true)
        );

        // Hyprland lists when `hyprctl monitors` answered, but this build
        // cannot move the window there: the compositor decides.
        assert_eq!(
            row(Platform::Wayland(Compositor::Hyprland { outputs: true })),
            (Placement::CompositorDecides, true)
        );
        assert_eq!(
            row(Platform::Wayland(Compositor::Hyprland { outputs: false })),
            (Placement::CompositorDecides, false)
        );
    }

    #[test]
    fn only_a_listless_compositor_decided_platform_explains_instead_of_listing() {
        assert!(
            share_policy(&Platform::Wayland(Compositor::Other("Sway".into())))
                .explains_compositor()
        );
        assert!(!share_policy(&Platform::Wayland(Compositor::Niri)).explains_compositor());
        assert!(
            share_policy(&Platform::Wayland(Compositor::Hyprland { outputs: false }))
                .explains_compositor(),
            "Hyprland without a list gets the explanation and the open action"
        );
        assert!(!share_policy(&Platform::X11).explains_compositor());
    }

    #[test]
    fn a_listed_screen_on_a_placing_compositor_says_it_cannot_place() {
        assert!(
            share_policy(&Platform::Wayland(Compositor::Hyprland { outputs: true }))
                .lists_but_cannot_place()
        );
        assert!(!share_policy(&Platform::Wayland(Compositor::Niri)).lists_but_cannot_place());
        assert!(!share_policy(&Platform::Windows).lists_but_cannot_place());
    }
}
