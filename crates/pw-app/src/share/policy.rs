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
    /// `outputs` is the honest result of that probe.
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
    /// A compositor window rule is how a screen is chosen; there is no live
    /// move.
    RuleOnly,
    /// No placement at all: the compositor decides where the window opens.
    CompositorDecides,
}

/// The one policy value the Share panel reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharePolicy {
    pub placement: Placement,
    /// Whether the Screen tab may list outputs.
    pub lists_screens: bool,
    /// Whether the Screen tab may offer a compositor window rule.
    pub window_rule: bool,
}

impl SharePolicy {
    /// Whether the Screen tab must explain that the compositor decides,
    /// instead of showing a list.
    pub fn explains_compositor(self) -> bool {
        !self.lists_screens && self.placement == Placement::CompositorDecides
    }

    /// Whether choosing a screen here can do anything beyond writing a rule.
    pub fn can_choose_live(self) -> bool {
        matches!(self.placement, Placement::DisplayId | Placement::LiveIpc)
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
            window_rule: false,
        },
        Platform::Wayland(Compositor::Niri) => SharePolicy {
            placement: Placement::LiveIpc,
            lists_screens: true,
            window_rule: true,
        },
        // Hyprland's own IPC lists monitors honestly; the rule is the part
        // that pins the window. When `hyprctl` did not answer, the rule is
        // still available and the list is not.
        Platform::Wayland(Compositor::Hyprland { outputs }) => SharePolicy {
            placement: Placement::RuleOnly,
            lists_screens: *outputs,
            window_rule: true,
        },
        // GNOME, KDE, Sway and everything else: no placement, no list, no
        // pretending.
        Platform::Wayland(Compositor::Other(_)) => SharePolicy {
            placement: Placement::CompositorDecides,
            lists_screens: false,
            window_rule: false,
        },
        Platform::Other(_) => SharePolicy {
            placement: Placement::CompositorDecides,
            lists_screens: false,
            window_rule: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(platform: Platform) -> (Placement, bool, bool) {
        let policy = share_policy(&platform);
        (policy.placement, policy.lists_screens, policy.window_rule)
    }

    #[test]
    fn the_policy_table_covers_every_platform() {
        // Windows and X11: display_id is honoured, so the Screen tab lists.
        assert_eq!(row(Platform::Windows), (Placement::DisplayId, true, false));
        assert_eq!(row(Platform::X11), (Placement::DisplayId, true, false));
        assert_eq!(row(Platform::MacOs), (Placement::DisplayId, true, false));

        // Wayland with no placement IPC: no list, no rule, an explanation.
        for name in ["GNOME", "KDE", "Sway", "weston", "unknown"] {
            let platform = Platform::Wayland(Compositor::Other(name.to_string()));
            assert_eq!(
                row(platform),
                (Placement::CompositorDecides, false, false),
                "{name} has no placement IPC"
            );
        }
        assert_eq!(
            row(Platform::Other("unknown session".into())),
            (Placement::CompositorDecides, false, false)
        );

        // niri: live IPC placement and a rule.
        assert_eq!(
            row(Platform::Wayland(Compositor::Niri)),
            (Placement::LiveIpc, true, true)
        );

        // Hyprland with an honest `hyprctl monitors`: list and rule.
        assert_eq!(
            row(Platform::Wayland(Compositor::Hyprland { outputs: true })),
            (Placement::RuleOnly, true, true)
        );
        // Hyprland whose IPC did not answer: the rule remains the only path.
        assert_eq!(
            row(Platform::Wayland(Compositor::Hyprland { outputs: false })),
            (Placement::RuleOnly, false, true)
        );
    }

    #[test]
    fn only_a_compositor_decided_platform_explains_instead_of_listing() {
        assert!(
            share_policy(&Platform::Wayland(Compositor::Other("Sway".into())))
                .explains_compositor()
        );
        assert!(!share_policy(&Platform::Wayland(Compositor::Niri)).explains_compositor());
        assert!(
            !share_policy(&Platform::Wayland(Compositor::Hyprland { outputs: false }))
                .explains_compositor(),
            "Hyprland without a list still offers its rule"
        );
        assert!(!share_policy(&Platform::X11).explains_compositor());
    }
}
