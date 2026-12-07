//! The token context menu: the shell's chrome around the app's commands.

use super::*;

use crate::{SelectionAction, SelectionMenu};

pub(crate) const MENU_WIDTH: f32 = 176.0;
const MENU_ROW: f32 = 30.0;
const MENU_PAD: f32 = 4.0;
const MENU_GAP: f32 = 2.0;
pub(crate) const MENU_HEIGHT: f32 = MENU_PAD * 2.0 + MENU_ROW * 4.0 + MENU_GAP * 3.0;
const MENU_EDGE: f32 = 8.0;

/// An open token context menu, at the point the DM right-clicked.
#[derive(Debug, Clone)]
pub(crate) struct ContextMenu {
    at: (f32, f32),
    items: SelectionMenu,
}

impl ContextMenu {
    /// Clamp the menu into the window, so a right-click near an edge does
    /// not open it off screen.
    pub(crate) fn new(at: (f32, f32), view: (f32, f32), items: SelectionMenu) -> Self {
        let x =
            at.0.min((view.0 - MENU_WIDTH - MENU_EDGE).max(MENU_EDGE))
                .max(MENU_EDGE);
        let y =
            at.1.min((view.1 - MENU_HEIGHT - MENU_EDGE).max(MENU_EDGE))
                .max(MENU_EDGE);
        Self { at: (x, y), items }
    }

    pub(crate) fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.at.0
            && x <= self.at.0 + MENU_WIDTH
            && y >= self.at.1
            && y <= self.at.1 + MENU_HEIGHT
    }

    fn rect(&self) -> HudRect {
        HudRect {
            x: self.at.0,
            y: self.at.1,
            width: MENU_WIDTH,
            height: MENU_HEIGHT,
        }
    }
}

impl DmView {
    /// Draw the context menu over the map.
    pub(crate) fn token_menu(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let Some(menu) = model.read(cx).context_menu.clone() else {
            return div().into_any_element();
        };
        let rect = menu.rect();
        let rows = [
            (
                SelectionAction::Copy,
                pw_i18n::t("chrome.token_menu.copy"),
                "icons/copy.svg",
                menu.items.copy,
            ),
            (
                SelectionAction::Paste,
                pw_i18n::t("chrome.token_menu.paste"),
                "icons/clipboard-paste.svg",
                menu.items.paste,
            ),
            (
                SelectionAction::Duplicate,
                pw_i18n::t("chrome.token_menu.duplicate"),
                "icons/copy-plus.svg",
                menu.items.duplicate,
            ),
            (
                SelectionAction::Delete,
                pw_i18n::t("chrome.token_menu.delete"),
                "icons/delete.svg",
                menu.items.delete,
            ),
        ];
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(MENU_GAP))
            .w(px(MENU_WIDTH))
            .p(px(MENU_PAD))
            .rounded(px(8.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_lg();
        for (index, (action, label, icon, enabled)) in rows.into_iter().enumerate() {
            let model_for_action = model.clone();
            body = body.child(
                Button::new(("pw-token-menu", index))
                    .ghost()
                    .justify_start()
                    .icon(
                        Icon::default()
                            .path(icon)
                            .w(px(15.0))
                            .h(px(15.0))
                            .text_color(if enabled {
                                cx.theme().muted_foreground
                            } else {
                                cx.theme().muted_foreground.opacity(0.5)
                            }),
                    )
                    .child(chrome_text(label))
                    .w_full()
                    .h(px(MENU_ROW))
                    .disabled(!enabled)
                    .on_click(move |_, _, cx| {
                        model_for_action.update(cx, |model, cx| {
                            model.run_selection_action(action, cx);
                        });
                    }),
            );
        }
        div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .child(body)
            .into_any_element()
    }
}
