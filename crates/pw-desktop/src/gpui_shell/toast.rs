//! The one transient report surface: a stack of toasts over whatever screen
//! is showing.
//!
//! A toast is for the result of an action, not for a field's validation: the
//! panels keep their errors beside the control that asked, and the screens
//! keep the configuration errors that stay true until the file changes. What
//! moves here is the sentence a successful operation used to leave in a
//! status row, where it either scrolled out of view or stayed for ever.
//!
//! The stack never takes the keyboard. It sits at the bottom right, above the
//! status row, with `role="status"` and a name, so a screen reader's polite
//! live region announces the latest sentence without moving focus. A toast
//! dismisses itself; pointing at it pauses that clock, because a sentence the
//! DM is reading must not vanish. An operation the disk can reverse carries
//! one Undo action for as long as the toast lives.

use super::*;
use crate::NoticeAction;
use pw_store::library::Campaign;

/// How serious a report is. Colour is never the only carrier: each toast has
/// an icon whose shape differs a success from a warning from a failure, and
/// the sentence itself says what happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToastSeverity {
    Success,
    Warning,
    Error,
}

impl ToastSeverity {
    /// How long the toast stays when nothing points at it.
    fn lifetime(self) -> Duration {
        match self {
            Self::Success => Duration::from_secs(6),
            Self::Warning => Duration::from_secs(9),
            Self::Error => Duration::from_secs(12),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Success => "icons/circle-check.svg",
            Self::Warning => "icons/triangle-alert.svg",
            Self::Error => "icons/circle-x.svg",
        }
    }
}

/// What a toast's one action does. The operations kept here are the ones the
/// disk can genuinely reverse; anything else gets no button rather than a
/// button that only pretends.
#[derive(Debug, Clone)]
pub(crate) enum ToastAction {
    /// Put a trashed map back where it was.
    RestoreMap { campaign: Campaign, entry: String },
    /// Put a map back in the category it came from.
    MoveMapBack {
        path: std::path::PathBuf,
        folder: Option<String>,
    },
    /// Put a note back in the folder it came from.
    MoveNoteBack {
        relative_path: String,
        folder: Option<String>,
    },
    /// Put a deleted note's file back.
    RestoreNote {
        trashed: std::path::PathBuf,
        original: std::path::PathBuf,
    },
    /// Put a deleted media item back from the campaign's media trash.
    RestoreMedia {
        campaign: std::path::PathBuf,
        id: String,
    },
    /// Put a media item back in the folder it came from.
    MoveMedia {
        campaign: std::path::PathBuf,
        relative: String,
        folder: Option<String>,
    },
}

/// One notice waiting to become a toast: its severity, sentence and action.
type PendingToast = (ToastSeverity, String, Option<(String, ToastAction)>);

/// One toast on the stack.
#[derive(Debug, Clone)]
pub(crate) struct Toast {
    pub(crate) id: u64,
    pub(crate) severity: ToastSeverity,
    pub(crate) message: String,
    pub(crate) action: Option<(String, ToastAction)>,
    /// Time left before it dismisses itself. Pointing at the toast stops the
    /// clock; leaving resumes it.
    pub(crate) remaining: Duration,
    pub(crate) hovered: bool,
}

/// The stack of toasts and the ticker that retires them.
#[derive(Debug, Default)]
pub(crate) struct ToastStack {
    pub(crate) items: Vec<Toast>,
    next_id: u64,
    /// One background ticker runs while the stack is not empty. A second
    /// toast joins the running ticker instead of starting another.
    ticking: bool,
}

impl ToastStack {
    fn push(
        &mut self,
        severity: ToastSeverity,
        message: String,
        action: Option<(String, ToastAction)>,
    ) -> bool {
        // A repeated sentence is one report, not two: operations are
        // idempotent enough that the DM pressing twice sees one stack entry.
        if self
            .items
            .iter()
            .any(|toast| toast.message == message && toast.severity == severity)
        {
            return false;
        }
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.items.push(Toast {
            id: self.next_id,
            severity,
            message,
            action,
            remaining: severity.lifetime(),
            hovered: false,
        });
        // Four is enough to say what happened without covering the screen;
        // the oldest goes first.
        while self.items.len() > 4 {
            self.items.remove(0);
        }
        true
    }
}

impl Model {
    /// The stack the DM's window draws.
    pub(crate) fn toasts(&self) -> &[Toast] {
        &self.toasts.items
    }

    /// Report an action's result. Starts the ticker when it is not running.
    pub(crate) fn toast(
        &mut self,
        severity: ToastSeverity,
        message: String,
        action: Option<(String, ToastAction)>,
        cx: &mut Context<Self>,
    ) {
        if !self.toasts.push(severity, message, action) {
            return;
        }
        // A proof picture cannot wait out the success's six seconds; the hold
        // keeps every toast it is asked to show on screen until the run ends.
        if std::env::var("PLANEWEAVER_GPUI_TOAST_HOLD").is_ok_and(|value| value != "0") {
            if let Some(last) = self.toasts.items.last_mut() {
                last.remaining = Duration::from_secs(3600);
                last.hovered = true;
            }
        }
        if !self.toasts.ticking {
            self.toasts.ticking = true;
            cx.spawn(async move |this, cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let keep = this.update(cx, |model, cx| {
                    model.tick_toasts(Duration::from_millis(200));
                    cx.notify();
                    !model.toasts.items.is_empty()
                });
                if !matches!(keep, Ok(true)) {
                    if let Ok(()) = this.update(cx, |model, _| model.toasts.ticking = false) {
                        // Nothing left; the ticker stops with the last toast.
                    }
                    break;
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// Retire what has outlived its sentence. A hovered toast keeps its time.
    fn tick_toasts(&mut self, elapsed: Duration) {
        for toast in &mut self.toasts.items {
            if !toast.hovered {
                toast.remaining = toast.remaining.saturating_sub(elapsed);
            }
        }
        self.toasts.items.retain(|toast| !toast.remaining.is_zero());
    }

    /// Pause or resume one toast's clock.
    pub(crate) fn hover_toast(&mut self, id: u64, hovered: bool, cx: &mut Context<Self>) {
        if let Some(toast) = self.toasts.items.iter_mut().find(|toast| toast.id == id) {
            toast.hovered = hovered;
            cx.notify();
        }
    }

    /// Dismiss one toast now.
    pub(crate) fn dismiss_toast(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.items.retain(|toast| toast.id != id);
        cx.notify();
    }

    /// Run a toast's Undo and retire it.
    pub(crate) fn run_toast_action(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(toast) = self
            .toasts
            .items
            .iter()
            .find(|toast| toast.id == id)
            .cloned()
        else {
            return;
        };
        self.toasts.items.retain(|candidate| candidate.id != id);
        let Some((_, action)) = toast.action else {
            return;
        };
        match action {
            ToastAction::RestoreMap { campaign, entry } => {
                if let Err(error) = self.app.library_restore_in(&campaign, &entry) {
                    self.toast(ToastSeverity::Error, error, None, cx);
                }
            }
            ToastAction::MoveMapBack { path, folder } => {
                if let Err(error) = self.app.home_move_map_to_category(&path, folder.as_deref()) {
                    self.toast(ToastSeverity::Error, error, None, cx);
                }
            }
            ToastAction::MoveNoteBack {
                relative_path,
                folder,
            } => {
                let result = if self.app.home().is_some() {
                    self.app
                        .home_move_note_to_folder(&relative_path, folder.as_deref())
                } else {
                    self.app
                        .notes_panel_move_note_to_folder(&relative_path, folder.as_deref())
                };
                if let Err(error) = result {
                    self.toast(ToastSeverity::Error, error, None, cx);
                }
            }
            ToastAction::RestoreNote { trashed, original } => {
                if let Err(error) = self.app.home_restore_note(&trashed, &original) {
                    self.toast(ToastSeverity::Error, error, None, cx);
                }
            }
            ToastAction::RestoreMedia { campaign, id } => {
                if self.app.media.campaign.as_deref() != Some(campaign.as_path()) {
                    self.toast(
                        ToastSeverity::Error,
                        pw_i18n::t("media.error.wrong_campaign").to_string(),
                        None,
                        cx,
                    );
                } else if let Err(error) = self.app.media_restore(&id) {
                    self.toast(ToastSeverity::Error, error, None, cx);
                }
            }
            ToastAction::MoveMedia {
                campaign,
                relative,
                folder,
            } => {
                if self.app.media.campaign.as_deref() != Some(campaign.as_path()) {
                    self.toast(
                        ToastSeverity::Error,
                        pw_i18n::t("media.error.wrong_campaign").to_string(),
                        None,
                        cx,
                    );
                } else if let Err(error) = self.app.media_move_to(&relative, folder.as_deref()) {
                    self.toast(ToastSeverity::Error, error, None, cx);
                }
            }
        }
        cx.notify();
    }

    /// Put the proof stack on screen for a screenshot.
    ///
    /// Off unless asked for. The three severities and an Undo are on the
    /// picture so the proof shows the states the surface can take, not only
    /// the empty one.
    pub(crate) fn seed_proof_toasts(&mut self, cx: &mut Context<Self>) {
        if !std::env::var("PLANEWEAVER_GPUI_TOAST").is_ok_and(|value| value != "0") {
            return;
        }
        let undo = self
            .app
            .home()
            .and_then(|home| home.notes().first())
            .map(|entry| {
                (
                    pw_i18n::t("toast.undo").to_string(),
                    ToastAction::MoveNoteBack {
                        relative_path: entry.relative_path.clone(),
                        folder: None,
                    },
                )
            });
        self.toast(
            ToastSeverity::Success,
            pw_i18n::t_args(
                "home.note.folder.moved",
                &[("name", "The Gate"), ("folder", "lore")],
            ),
            undo,
            cx,
        );
        self.toast(
            ToastSeverity::Warning,
            pw_i18n::t("chrome.share.sharing_now").to_string(),
            None,
            cx,
        );
        self.toast(
            ToastSeverity::Error,
            pw_i18n::t_args(
                "home.error.category",
                &[("reason", "the folder is not empty")],
            ),
            None,
            cx,
        );
        // A picture cannot wait out the 6 s success: the proof hook pauses
        // every seeded toast so the three severities and Undo are all on it.
        if std::env::var("PLANEWEAVER_GPUI_TOAST_HOLD").is_ok_and(|value| value != "0") {
            for toast in &mut self.toasts.items {
                toast.hovered = true;
            }
        }
    }

    /// Move every notice a screen or panel has just left into the stack.
    ///
    /// The fields stay the single place an operation reports to, so `pw-app`
    /// needs no window; the shell is what turns them into toasts. Draining is
    /// one-way: once the sentence is a toast, the field is empty and cannot
    /// reappear on a later frame.
    pub(crate) fn drain_notices(&mut self, cx: &mut Context<Self>) {
        let mut pending: Vec<PendingToast> = Vec::new();
        if let Some(home) = self.app.home_mut() {
            if let Some(message) = home.notice.take() {
                let action = home
                    .notice_action
                    .take()
                    .map(|action| (pw_i18n::t("toast.undo").to_string(), toast_action(action)));
                pending.push((ToastSeverity::Success, message, action));
            }
        }
        if let Some(message) = self.app.notes_panel.notice.take() {
            let action = self
                .app
                .notes_panel
                .notice_action
                .take()
                .map(|action| (pw_i18n::t("toast.undo").to_string(), toast_action(action)));
            pending.push((ToastSeverity::Success, message, action));
        }
        if let Some(message) = self.app.library_notice.take() {
            let action = self
                .app
                .library_notice_action
                .take()
                .map(|action| (pw_i18n::t("toast.undo").to_string(), toast_action(action)));
            pending.push((ToastSeverity::Success, message, action));
        }
        if let Some(message) = self.app.media.notice.take() {
            let action = self
                .app
                .media
                .notice_action
                .take()
                .map(|action| (pw_i18n::t("toast.undo").to_string(), toast_action(action)));
            pending.push((ToastSeverity::Success, message, action));
        }
        if let Some(message) = self.app.settings_notice.take() {
            pending.push((ToastSeverity::Success, message, None));
        }
        // The casting tool's help is a paragraph the panel keeps while a
        // destination is chosen, not a report of something that finished;
        // it stays inline and out of the stack.
        if !matches!(
            self.app.share.notice.as_deref(),
            Some(message) if message == crate::gpui_shell::share::tool_help()
        ) {
            if let Some(message) = self.app.share.notice.take() {
                pending.push((ToastSeverity::Warning, message, None));
            }
        }
        if let Some(message) = self.app.share_notice.take() {
            pending.push((ToastSeverity::Warning, message, None));
        }
        for (severity, message, action) in pending {
            self.toast(severity, message, action, cx);
        }
    }
}

/// A toast action for a notice, with the campaign the undo needs.
///
/// A map move and a note move name their file directly, so they need no
/// campaign; a restore names a trash entry inside one.
fn toast_action(action: NoticeAction) -> ToastAction {
    match action {
        NoticeAction::RestoreMap { campaign, entry } => ToastAction::RestoreMap { campaign, entry },
        NoticeAction::MoveMap { path, folder } => ToastAction::MoveMapBack { path, folder },
        NoticeAction::MoveNote {
            relative_path,
            folder,
        } => ToastAction::MoveNoteBack {
            relative_path,
            folder,
        },
        NoticeAction::RestoreNote { trashed, original } => {
            ToastAction::RestoreNote { trashed, original }
        }
        NoticeAction::RestoreMedia { campaign, id } => ToastAction::RestoreMedia { campaign, id },
        NoticeAction::MoveMedia {
            campaign,
            relative,
            folder,
        } => ToastAction::MoveMedia {
            campaign,
            relative,
            folder,
        },
    }
}

impl DmView {
    /// The toast stack, drawn over the screen.
    ///
    /// It is a later sibling than the screen's own content and never a scrim:
    /// the surface under it stays usable. The stack does not register a focus
    /// handle and its controls are not tab stops, so the keyboard stays where
    /// it was when the action that reported ran.
    pub(crate) fn toast_layer(&self, cx: &mut Context<Self>) -> AnyElement {
        let toasts: Vec<Toast> = self.model.read(cx).toasts().to_vec();
        if toasts.is_empty() {
            return div().into_any_element();
        }
        // A sheet (and the global Settings screen) keeps its one primary
        // action in a foot outside the scroll region. The stack's usual
        // 48-point inset lands on that foot at the minimum window, so with a
        // sheet open it rises above the foot and the bottom row instead of
        // covering the control the DM just used.
        let panel_open = self.model.read(cx).app.panel_open();
        let bottom = if panel_open { 48.0 + 56.0 } else { 48.0 };
        let latest = toasts
            .last()
            .map(|toast| toast.message.clone())
            .unwrap_or_default();
        let mut stack = div()
            .id("pw-toast-stack")
            .absolute()
            .right(px(20.0))
            .bottom(px(bottom))
            .w(px(340.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .role(gpui_kit::Role::Status)
            .aria_label(latest)
            .debug_selector(|| "pw-toast-stack".into());
        for toast in toasts.iter().rev() {
            stack = stack.child(self.toast_card(toast, cx));
        }
        stack.into_any_element()
    }

    fn toast_card(&self, toast: &Toast, cx: &mut Context<Self>) -> AnyElement {
        let hover_model = self.model.clone();
        let dismiss_model = self.model.clone();
        let id = toast.id;
        let mut card = div()
            .id(("pw-toast", id))
            .w_full()
            .flex()
            .items_start()
            .gap(px(9.0))
            .p(px(10.0))
            .rounded(px(9.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(match toast.severity {
                ToastSeverity::Error => cx.theme().danger,
                _ => cx.theme().border,
            })
            .shadow_lg()
            .role(gpui_kit::Role::Alert)
            .aria_label(toast.message.clone())
            .debug_selector(|| "pw-toast".into())
            .on_hover(move |hovered, _, cx| {
                hover_model.update(cx, |model, cx| model.hover_toast(id, *hovered, cx));
            })
            .child(
                Icon::default()
                    .path(toast.severity.icon())
                    .w(px(15.0))
                    .h(px(15.0))
                    .mt(px(1.0))
                    .flex_shrink_0()
                    .text_color(match toast.severity {
                        ToastSeverity::Error => cx.theme().danger,
                        _ => cx.theme().foreground,
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.0))
                    .line_height(relative(1.35))
                    .text_color(cx.theme().foreground)
                    .child(toast.message.clone()),
            );
        if let Some((label, _)) = &toast.action {
            let action_model = self.model.clone();
            let label = label.clone();
            let action = Button::new(("pw-toast-action", id))
                .ghost()
                .h(px(24.0))
                .tab_stop(false)
                .label(label)
                .accessibility_label(pw_i18n::t_args(
                    "toast.undo.label",
                    &[("message", &toast.message)],
                ))
                .on_click(move |_, _, cx| {
                    action_model.update(cx, |model, cx| model.run_toast_action(id, cx));
                })
                .into_any_element();
            card = card.child(action);
        }
        let close = Button::new(("pw-toast-close", id))
            .ghost()
            .w(px(24.0))
            .h(px(24.0))
            .tab_stop(false)
            .icon(
                Icon::default()
                    .path("icons/x.svg")
                    .w(px(13.0))
                    .h(px(13.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .tooltip(pw_i18n::t("toast.dismiss"))
            .accessibility_label(pw_i18n::t("toast.dismiss"))
            .on_click(move |_, _, cx| {
                dismiss_model.update(cx, |model, cx| model.dismiss_toast(id, cx));
            })
            .into_any_element();
        card.child(close).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn a_success_outlives_a_warning_less_than_a_failure() {
        assert!(ToastSeverity::Success.lifetime() < ToastSeverity::Warning.lifetime());
        assert!(ToastSeverity::Warning.lifetime() < ToastSeverity::Error.lifetime());
    }

    #[::core::prelude::v1::test]
    fn the_stack_keeps_four_and_treats_a_repeat_as_one_report() {
        let mut stack = ToastStack::default();
        assert!(stack.push(ToastSeverity::Success, "first".into(), None));
        assert!(
            !stack.push(ToastSeverity::Success, "first".into(), None),
            "the same sentence does not stack twice"
        );
        for index in 0..5 {
            stack.push(ToastSeverity::Success, format!("message {index}"), None);
        }
        assert_eq!(stack.items.len(), 4);
        assert_eq!(stack.items.last().unwrap().message, "message 4");
    }

    #[::core::prelude::v1::test]
    fn hovering_pauses_the_clock_and_leaving_resumes_it() {
        let mut stack = ToastStack::default();
        stack.push(ToastSeverity::Success, "saved".into(), None);
        stack.items[0].hovered = true;
        let before = stack.items[0].remaining;
        for _ in 0..20 {
            for toast in &mut stack.items {
                if !toast.hovered {
                    toast.remaining = toast.remaining.saturating_sub(Duration::from_millis(200));
                }
            }
        }
        assert_eq!(
            stack.items[0].remaining, before,
            "a hovered toast keeps its time"
        );
        stack.items[0].hovered = false;
        for _ in 0..20 {
            for toast in &mut stack.items {
                if !toast.hovered {
                    toast.remaining = toast.remaining.saturating_sub(Duration::from_millis(200));
                }
            }
        }
        assert!(
            stack.items[0].remaining < before,
            "leaving resumes the clock"
        );
    }

    #[::core::prelude::v1::test]
    fn a_media_move_and_delete_keep_the_undo_they_need() {
        let campaign = std::path::PathBuf::from("/tmp/campaign");
        let moved = toast_action(crate::NoticeAction::MoveMedia {
            campaign: campaign.clone(),
            relative: "Chapter 1/keep.png".to_string(),
            folder: None,
        });
        assert!(matches!(
            moved,
            ToastAction::MoveMedia {
                relative,
                folder: None,
                ..
            } if relative == "Chapter 1/keep.png"
        ));
        let restored = toast_action(crate::NoticeAction::RestoreMedia {
            campaign,
            id: "1789".to_string(),
        });
        assert!(matches!(
            restored,
            ToastAction::RestoreMedia { id, .. } if id == "1789"
        ));
    }
}
