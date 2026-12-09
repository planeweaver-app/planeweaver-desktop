//! The Share picker: one list of destinations, the last one first.
//!
//! The control is the app's cast button: one press opens this popover, and a
//! press on a row shares there. Screens and network receivers are the same
//! list, not two tabs, so switching destination never means closing one view
//! and opening another. It is a floating card, not a right-hand sheet, so
//! Maps, Tokens or Settings can stay open and usable beside it.

use super::*;

use pw_app::share::{destination_list, DestinationList, Discovery, ShareDestination};

/// The popover's inner padding on every side.
const SHARE_PADDING: f32 = 14.0;
/// The popover's border is 1 px on each side.
#[cfg(test)]
const SHARE_BORDER: f32 = 1.0;
/// The column inside the fixed-width popover, when it has its full width.
#[cfg(test)]
const SHARE_CONTENT_WIDTH: f32 = SHARE_MENU_WIDTH - 2.0 * SHARE_PADDING - 2.0 * SHARE_BORDER;

/// A destination row is a primary target: 44 px, like the tool rows.
const DESTINATION_HEIGHT: f32 = 44.0;

impl DmView {
    /// The Share popover, anchored under its own control and beside any
    /// sheet. The card is capped above the bottom row so the view switch and
    /// the shortcut hint keep their place.
    pub(crate) fn share_dropdown(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let layout = self.hud_layout(cx);
        let Some(slot) = layout.share_menu else {
            return div().into_any_element();
        };
        let (list, sharing, notice) = {
            let model = model.read(cx);
            (
                destination_list(&model.app.share),
                model.app.is_sharing(),
                model.app.share.notice.clone(),
            )
        };
        // At the minimum window with a sheet open the card narrows to the
        // stage; the title still names it, and the purpose line yields its
        // two wrapped lines so the destinations below stay in view.
        let narrow = slot.width < 340.0;
        let model_for_close = model.clone();
        let close = Button::new("pw-share-close")
            .ghost()
            .icon(Icon::default().path("icons/x.svg").w(px(16.0)).h(px(16.0)))
            .tooltip(pw_i18n::t("chrome.share.close.tooltip"))
            .accessibility_label(pw_i18n::t("chrome.share.close.label"))
            .on_click(move |_, _, cx| {
                model_for_close.update(cx, |model, cx| {
                    model.app.close_share();
                    cx.notify();
                });
            });
        let header = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .child(
                                Icon::default()
                                    .path("icons/cast.svg")
                                    .w(px(17.0))
                                    .h(px(17.0))
                                    .text_color(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().foreground)
                                    .child(pw_i18n::t("panel.share.title")),
                            ),
                    )
                    .child(close),
            )
            .when(!narrow, |header| {
                header.child(
                    div()
                        .text_size(px(11.0))
                        .line_height(relative(1.4))
                        .text_color(cx.theme().muted_foreground)
                        .child(pw_i18n::t("panel.share.description")),
                )
            })
            .child(Separator::horizontal());

        let mut body = div().flex().flex_col().w_full().min_w_0().gap(px(16.0));
        if let Some(notice) = notice {
            body = body.child(panel_status(StatusTone::Warning, notice, cx));
        }
        if sharing {
            body = body.child(panel_status(
                StatusTone::Success,
                pw_i18n::t("chrome.share.sharing_now"),
                cx,
            ));
        }
        body = body.child(self.destination_group(model, &list, sharing, cx));
        body = body.child(self.screens_group(model, &list, cx));
        body = body.child(self.network_group(model, &list, cx));
        body = body.child(self.address_group(model, cx));

        div()
            .absolute()
            .left(px(slot.x))
            .top(px(slot.y))
            .w(px(slot.width))
            .max_h(px(slot.height))
            .flex()
            .flex_col()
            .rounded(px(14.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_lg()
            .child({
                let mut content = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .min_w_0()
                    .p(px(SHARE_PADDING))
                    .gap(px(10.0))
                    .child(header);
                content = content.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .id("pw-share-body")
                        .pr(px(8.0))
                        .overflow_y_scrollbar()
                        .child(body),
                );
                if sharing {
                    // The stop action is a fixed foot, not the last row of a
                    // long scroll: a live share is always one press from
                    // stopping, at every height.
                    let stop_model = model.clone();
                    let stop = Button::new("pw-share-stop")
                        .danger()
                        .w_full()
                        .icon(
                            Icon::default()
                                .path("icons/square.svg")
                                .w(px(13.0))
                                .h(px(13.0)),
                        )
                        .child(chrome_text(pw_i18n::t("share.button.stop")))
                        .tooltip(pw_i18n::t("chrome.share.stop_tooltip"))
                        .accessibility_label(pw_i18n::t("share.button.stop"))
                        .on_click(move |_, _, cx| {
                            stop_model.update(cx, |model, cx| model.stop_sharing(cx));
                        });
                    content = content.child(panel_footer(vec![stop.into_any_element()], cx));
                }
                content
            })
            .into_any_element()
    }

    /// The remembered destination, first in the list, marked as the last one
    /// used. It is not repeated in the group below it.
    fn destination_group(
        &self,
        model: &Entity<Model>,
        list: &DestinationList,
        sharing: bool,
        cx: &App,
    ) -> AnyElement {
        let Some(destination) = list.last.clone() else {
            return div().into_any_element();
        };
        let available = destination.is_available(&model.read(cx).app.share);
        let suffix = if !available {
            Some(pw_i18n::t("chrome.share.last_not_connected").to_string())
        } else if sharing {
            Some(pw_i18n::t("chrome.share.sharing_row").to_string())
        } else {
            None
        };
        panel_section(
            pw_i18n::t("chrome.share.last_used"),
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(destination_rows(
                    model,
                    std::iter::once((destination, true, available, suffix)),
                    "pw-share-last",
                    cx,
                ))
                .into_any_element(),
            cx,
        )
    }

    /// The screens this machine can put the players' window on.
    fn screens_group(&self, model: &Entity<Model>, list: &DestinationList, cx: &App) -> AnyElement {
        let (policy, note) = {
            let model = model.read(cx);
            (model.app.share.policy, model.app.share.screens_note.clone())
        };
        let mut content = div().flex().flex_col().w_full().min_w_0().gap(px(8.0));
        if !policy.lists_screens {
            if policy.explains_compositor() {
                content = content.child(hint(pw_i18n::t("chrome.share.compositor_explains"), cx));
                let auto_model = model.clone();
                content = content.child(
                    Button::new("pw-share-screen-auto")
                        .primary()
                        .w_full()
                        .child(chrome_text(pw_i18n::t("chrome.share.open_players")))
                        .on_click(move |_, _, cx| {
                            auto_model.update(cx, |model, cx| model.share_screen_auto(cx));
                        }),
                );
            } else {
                content = content.child(hint(
                    note.as_deref()
                        .unwrap_or(pw_i18n::t("chrome.share.no_screens")),
                    cx,
                ));
            }
            return panel_section(
                pw_i18n::t("chrome.share.screens"),
                content.into_any_element(),
                cx,
            );
        }
        if list.screens.is_empty() {
            content = content.child(hint(
                note.as_deref()
                    .unwrap_or(pw_i18n::t("chrome.share.no_screens")),
                cx,
            ));
        } else {
            content = content.child(destination_rows(
                model,
                list.screens
                    .iter()
                    .cloned()
                    .map(|screen| (ShareDestination::Screen(screen), false, true, None)),
                "pw-share-screen",
                cx,
            ));
        }
        if policy.lists_but_cannot_place() {
            content = content.child(hint(pw_i18n::t("chrome.share.compositor_cannot_place"), cx));
        }
        panel_section(
            pw_i18n::t("chrome.share.screens"),
            content.into_any_element(),
            cx,
        )
    }

    /// The receivers on the network, and the addresses that worked before.
    fn network_group(&self, model: &Entity<Model>, list: &DestinationList, cx: &App) -> AnyElement {
        let (tool, discovery) = {
            let model = model.read(cx);
            (model.share.tool.clone(), model.app.share.discovery.clone())
        };
        let mut content = div().flex().flex_col().w_full().min_w_0().gap(px(8.0));
        let Some(_tool) = tool else {
            content = content.child(hint(&tool_help(), cx));
            content = content.child(hint(pw_i18n::t("chrome.share.tool_reads_map"), cx));
            return panel_section(
                pw_i18n::t("chrome.share.network"),
                content.into_any_element(),
                cx,
            );
        };

        let refresh_model = model.clone();
        let header = div()
            .flex()
            .w_full()
            .min_w_0()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(section_label(pw_i18n::t("chrome.share.network"), cx))
            .child(
                Button::new("pw-share-discover")
                    .ghost()
                    .flex_shrink_0()
                    .icon(
                        Icon::default()
                            .path("icons/search.svg")
                            .w(px(13.0))
                            .h(px(13.0)),
                    )
                    .child(chrome_text(if discovery.is_searching() {
                        pw_i18n::t("chrome.share.searching_button")
                    } else {
                        pw_i18n::t("chrome.share.search_again")
                    }))
                    .on_click(move |_, _, cx| {
                        refresh_model.update(cx, |model, cx| model.start_discovery(cx));
                    }),
            );
        match &discovery {
            Discovery::Searching => {
                content = content.child(hint(pw_i18n::t("share.discovery.searching"), cx));
            }
            Discovery::Found(receivers) if !receivers.is_empty() => {
                content = content.child(destination_rows(
                    model,
                    list.receivers
                        .iter()
                        .cloned()
                        .map(|target| (ShareDestination::Cast(target), false, true, None)),
                    "pw-share-receiver",
                    cx,
                ));
            }
            _ => {
                content = content.child(hint(&discovery.summary(), cx));
            }
        }
        if !list.recent.is_empty() {
            content = content.child(
                div()
                    .pt(px(4.0))
                    .child(section_label(pw_i18n::t("chrome.share.recent"), cx)),
            );
            content = content.child(destination_rows(
                model,
                list.recent
                    .iter()
                    .cloned()
                    .map(|target| (ShareDestination::Cast(target), false, true, None)),
                "pw-share-recent",
                cx,
            ));
        }
        content = content.child(hint(pw_i18n::t("chrome.share.tool_reads_disk"), cx));
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .gap(px(8.0))
            .child(header)
            .child(content)
            .into_any_element()
    }

    /// A receiver named by address: the path that works when multicast does
    /// not.
    fn address_group(&self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let has_tool = model.read(cx).share.tool.is_some();
        if !has_tool {
            return div().into_any_element();
        }
        let address_model = model.clone();
        let content = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .gap(px(8.0))
            .child(
                Field::new()
                    .label(pw_i18n::t("chrome.share.receiver_address"))
                    .description(pw_i18n::t("chrome.share.receiver_example"))
                    .child(Input::new(&self.cast_address_input))
                    .w_full(),
            )
            .child(
                Button::new("pw-share-cast-address")
                    .outline()
                    .w_full()
                    .child(chrome_text(pw_i18n::t("chrome.share.cast_address")))
                    .on_click(move |_, _, cx| {
                        address_model.update(cx, |model, cx| {
                            let address = model.app.share.cast_address.clone();
                            model.share_cast_address(&address, cx);
                        });
                    }),
            )
            .child(hint(pw_i18n::t("chrome.share.multicast_hint"), cx));
        panel_section(
            pw_i18n::t("chrome.share.by_address"),
            content.into_any_element(),
            cx,
        )
    }
}

/// A column of destination rows.
///
/// Each row says what the destination is, not only its name: the second line
/// carries the address or the output id. The last-used destination is drawn
/// on the panel's selected surface and says "Last used" in words, so the
/// remembered choice is never a colour alone.
fn destination_rows(
    model: &Entity<Model>,
    rows: impl IntoIterator<Item = (ShareDestination, bool, bool, Option<String>)>,
    id_prefix: &'static str,
    cx: &App,
) -> AnyElement {
    let mut list = div().flex().flex_col().w_full().min_w_0().gap(px(2.0));
    for (index, (destination, selected, available, suffix)) in rows.into_iter().enumerate() {
        let row_model = model.clone();
        let target = destination.clone();
        let pressable = available;
        let name = destination.label().to_string();
        let details = destination.details();
        let icon = destination.icon();
        let accessible = match (selected, suffix.as_deref()) {
            (true, Some(suffix)) => format!("{name}, {details}, {suffix}"),
            (true, None) => format!(
                "{name}, {details}, {}",
                pw_i18n::t("chrome.share.last_used")
            ),
            (false, Some(suffix)) => format!("{name}, {details}, {suffix}"),
            (false, None) => format!("{name}, {details}"),
        };
        let suffix_element: Option<(String, Hsla)> = suffix.map(|suffix| {
            let ink = if available {
                cx.theme().primary
            } else {
                cx.theme().muted_foreground
            };
            (suffix, ink)
        });
        let mut row = ListItem::new((id_prefix, index))
            .accessibility_label(accessible)
            .min_h(px(DESTINATION_HEIGHT))
            .disabled(!available)
            .child(
                Icon::default()
                    .path(icon)
                    .w(px(16.0))
                    .h(px(16.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(cx.theme().foreground)
                            .whitespace_nowrap()
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(cx.theme().muted_foreground)
                            .whitespace_nowrap()
                            .child(details),
                    ),
            )
            .on_click(move |_, _, cx| {
                if !pressable {
                    return;
                }
                row_model.update(cx, |model, cx| match target.clone() {
                    ShareDestination::Screen(screen) => model.share_screen(screen, cx),
                    ShareDestination::Cast(receiver) => model.share_cast(receiver, cx),
                });
            });
        if let Some((suffix, ink)) = suffix_element {
            row = row.suffix(move |_, _| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ink)
                            .child(suffix.clone()),
                    )
                    .into_any_element()
            });
        }
        list = list.child(panel_row(selected, row, cx));
    }
    list.into_any_element()
}

fn section_label(text: &str, cx: &App) -> AnyElement {
    div()
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().foreground)
        .child(text.to_string())
        .into_any_element()
}

fn hint(text: &str, cx: &App) -> AnyElement {
    div()
        .text_size(px(11.0))
        .line_height(relative(1.4))
        .text_color(cx.theme().muted_foreground)
        .child(text.to_string())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::SHARE_CONTENT_WIDTH;

    /// The popover's content column has a definite width: a percentage inside
    /// the scroll body leaves the text's available width indefinite in the
    /// measure pass, which is how the old rule block failed to wrap. The
    /// destination rows rely on the same definite column.
    #[test]
    fn the_picker_content_column_is_definite() {
        assert_eq!(SHARE_CONTENT_WIDTH, 380.0 - 2.0 * 14.0 - 2.0 * 1.0);
    }
}
