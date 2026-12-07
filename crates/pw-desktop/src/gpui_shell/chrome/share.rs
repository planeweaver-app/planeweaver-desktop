//! The Share panel: two tabs, the targets each can reach, and the exact
//! rule text before anything is written.

use super::*;

use pw_app::share::{CastTarget, Discovery, Placement, ShareTab};

/// The dropdown's inner padding on every side.
const SHARE_PADDING: f32 = 14.0;
/// The dropdown's border is 1 px on each side.
const SHARE_BORDER: f32 = 1.0;
/// The column inside the fixed 380 px dropdown. The rule's code block gets
/// this width explicitly: a percentage width leaves the text's available
/// width indefinite in the scroll body's measure pass, so it would not wrap.
const SHARE_CONTENT_WIDTH: f32 = SHARE_MENU_WIDTH - 2.0 * SHARE_PADDING - 2.0 * SHARE_BORDER;
const RULE_CODE_PADDING: f32 = 8.0;
const RULE_ACTION_GAP: f32 = 6.0;

impl DmView {
    /// Share is a dropdown, not a sheet: it opens under its own control,
    /// takes the decision it was opened for, and closes again. The card is
    /// capped above the bottom row so the view switch and the shortcut hint
    /// keep their place.
    pub(crate) fn share_dropdown(
        &mut self,
        model: &Entity<Model>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let layout = self.hud_layout(cx);
        let Some(slot) = layout.share_menu else {
            return div().into_any_element();
        };
        let (tab, sharing, has_rule) = {
            let model = model.read(cx);
            (
                model.app.share.tab,
                model.app.is_sharing(),
                model.share.rule_prompt.is_some(),
            )
        };
        let mut tabs = div().flex().flex_col().gap(px(10.0));
        tabs = tabs.child(self.share_tabs(model, tab, cx));
        if sharing {
            tabs = tabs.child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().success)
                    .child(pw_i18n::t("chrome.share.sharing_now")),
            );
        }
        let body = match tab {
            ShareTab::Screen => self.screen_tab(model, cx),
            ShareTab::Chromecast => self.chromecast_tab(model, cx),
        };
        let model_for_close = model.clone();
        let close = Button::new("pw-share-close")
            .ghost()
            .icon(Icon::default().path("icons/x.svg").w(px(16.0)).h(px(16.0)))
            .tooltip(pw_i18n::t("chrome.share.close.tooltip"))
            .accessibility_label(pw_i18n::t("chrome.share.close.label"))
            .on_click(move |_, _, cx| {
                model_for_close.update(cx, |model, cx| model.close_panels(cx));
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
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(cx.theme().muted_foreground)
                    .child(pw_i18n::t("panel.share.description")),
            )
            .child(Separator::horizontal());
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
                    .child(header)
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .id("pw-share-body")
                            .pr(px(8.0))
                            .overflow_y_scrollbar()
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(tabs)
                            .child(body),
                    );
                if has_rule {
                    // The write action is a footer, not part of the scrolling
                    // prompt: it stays visible and reachable at every window
                    // height while the block itself scrolls.
                    let confirm_model = model.clone();
                    let cancel_model = model.clone();
                    content = content.child(rule_action_buttons(
                        move |_, cx| confirm_model.update(cx, |model, cx| model.confirm_rule(cx)),
                        move |_, cx| cancel_model.update(cx, |model, cx| model.cancel_rule(cx)),
                    ));
                }
                content
            })
            .into_any_element()
    }

    fn share_tabs(&self, model: &Entity<Model>, tab: ShareTab, cx: &App) -> AnyElement {
        let mut row = div().flex().gap(px(4.0)).w_full();
        for (index, candidate) in [ShareTab::Screen, ShareTab::Chromecast]
            .into_iter()
            .enumerate()
        {
            let model = model.clone();
            let selected = candidate == tab;
            row = row.child(
                div().flex_1().child(
                    Button::new(("pw-share-tab", index))
                        .selected(selected)
                        .when(selected, |button| button.primary())
                        .when(!selected, |button| button.ghost())
                        .w_full()
                        .child(chrome_text(candidate.label()))
                        .on_click(move |_, _, cx| {
                            model.update(cx, |model, cx| model.set_share_tab(candidate, cx));
                        }),
                ),
            );
        }
        let _ = cx;
        row.into_any_element()
    }

    fn screen_tab(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let (policy, screens, note, notice) = {
            let model = model.read(cx);
            (
                model.app.share.policy,
                model.app.share.screens.clone(),
                model.app.share.screens_note.clone(),
                model.app.share.notice.clone(),
            )
        };
        let mut body = div().flex().flex_col().w_full().min_w_0().gap(px(8.0));
        if let Some(notice) = notice {
            body = body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(cx.theme().warning)
                    .child(notice),
            );
        }

        if policy.lists_screens {
            body = body.child(section_label(pw_i18n::t("chrome.share.screens"), cx));
            if screens.is_empty() {
                body = body.child(hint(
                    note.as_deref()
                        .unwrap_or(pw_i18n::t("chrome.share.no_screens")),
                    cx,
                ));
            }
            for (index, screen) in screens.iter().enumerate() {
                let mut row = div().flex().w_full().gap(px(6.0)).items_center();
                let open_model = model.clone();
                let target = screen.clone();
                row = row.child(
                    div().flex_1().child(
                        Button::new(("pw-share-screen", index))
                            .w_full()
                            .child(chrome_text(screen.label.clone()))
                            .on_click(move |_, _, cx| {
                                open_model
                                    .update(cx, |model, cx| model.share_screen(target.clone(), cx));
                            }),
                    ),
                );
                if policy.window_rule {
                    let rule_model = model.clone();
                    let output = screen.id.clone();
                    let label = screen.label.clone();
                    row = row.child(
                        // The per-screen rule is an action, not a caption.
                        // A ghost button left it as bare text with no
                        // boundary or hitbox of its own; an outline button
                        // of the same height as the screen row reads as the
                        // second control it is.
                        Button::new(("pw-share-screen-rule", index))
                            .outline()
                            .h(px(32.0))
                            .w(px(76.0))
                            .flex_shrink_0()
                            .child(chrome_text(pw_i18n::t("chrome.share.rule.button")))
                            .tooltip(pw_i18n::t_args(
                                "chrome.share.rule.tooltip",
                                &[("screen", &label)],
                            ))
                            .accessibility_label(pw_i18n::t_args(
                                "chrome.share.rule.tooltip",
                                &[("screen", &label)],
                            ))
                            .on_click(move |_, _, cx| {
                                rule_model
                                    .update(cx, |model, cx| model.prompt_rule(output.clone(), cx));
                            }),
                    );
                }
                body = body.child(row);
            }
        }

        if policy.explains_compositor() {
            body = body.child(section_label(pw_i18n::t("chrome.share.placement"), cx));
            body = body.child(hint(pw_i18n::t("chrome.share.compositor_explains"), cx));
            let auto_model = model.clone();
            body = body.child(
                Button::new("pw-share-screen-auto")
                    .primary()
                    .child(chrome_text(pw_i18n::t("chrome.share.open_players")))
                    .on_click(move |_, _, cx| {
                        auto_model.update(cx, |model, cx| model.share_screen_auto(cx));
                    }),
            );
        } else if !policy.lists_screens && policy.window_rule {
            // Hyprland answered for the compositor but not for its monitors:
            // the rule remains, with an output name typed by hand.
            body = body.child(section_label(pw_i18n::t("chrome.share.window_rule"), cx));
            body = body.child(hint(
                note.as_deref()
                    .unwrap_or(pw_i18n::t("chrome.share.no_outputs")),
                cx,
            ));
            body = body.child(
                Field::new()
                    .label(pw_i18n::t("chrome.share.output_name"))
                    .description(pw_i18n::t("chrome.share.output_example"))
                    .child(Input::new(&self.rule_output_input))
                    .w_full(),
            );
            let rule_model = model.clone();
            let typed = model.read(cx).share.rule_output.clone();
            body = body.child(
                Button::new("pw-share-rule-typed")
                    .child(chrome_text(pw_i18n::t("chrome.share.preview_rule")))
                    .on_click(move |_, _, cx| {
                        rule_model.update(cx, |model, cx| {
                            let output = if model.share.rule_output.is_empty() {
                                typed.clone()
                            } else {
                                model.share.rule_output.clone()
                            };
                            model.prompt_rule(output, cx)
                        });
                    }),
            );
        }

        if policy.placement == Placement::RuleOnly && policy.lists_screens {
            body = body.child(hint(pw_i18n::t("chrome.share.rule_only_hint"), cx));
        }

        body = body.child(self.rule_prompt_area(model, cx));
        body.into_any_element()
    }

    fn rule_prompt_area(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let (prompt, notice) = {
            let model = model.read(cx);
            (
                model.share.rule_prompt.clone(),
                model.share.rule_notice.clone(),
            )
        };
        let mut body = div().flex().flex_col().w_full().min_w_0().gap(px(8.0));
        if let Some(prompt) = prompt {
            body = body.child(section_label(
                pw_i18n::t("chrome.share.rule_not_written"),
                cx,
            ));
            body = body.child(hint(
                &pw_i18n::t_args(
                    "chrome.share.rule_will_replace",
                    &[("path", &prompt.path.display().to_string())],
                ),
                cx,
            ));
            let mut code = div()
                .flex()
                .flex_col()
                // A definite width, not a percentage: a percentage leaves
                // the text's available width indefinite in the scroll body's
                // measure pass, so the long rule lines would not wrap.
                // GPUI's border-box width includes the padding.
                .w(px(SHARE_CONTENT_WIDTH))
                .min_w_0()
                .p(px(RULE_CODE_PADDING))
                .rounded(px(4.0))
                .bg(cx.theme().muted)
                .text_size(px(10.0))
                .text_color(cx.theme().foreground);
            for line in prompt.text.lines() {
                code = code.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .whitespace_normal()
                        .child(line.to_string()),
                );
            }
            body = body.child(code);
        }
        if let Some(notice) = notice {
            body = body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(cx.theme().success)
                    .child(notice),
            );
        }
        body.into_any_element()
    }

    fn chromecast_tab(&self, model: &Entity<Model>, cx: &mut Context<Self>) -> AnyElement {
        let (tool, discovery, notice) = {
            let model = model.read(cx);
            (
                model.share.tool.clone(),
                model.app.share.discovery.clone(),
                model.app.share.notice.clone(),
            )
        };
        let mut body = div().flex().flex_col().w_full().min_w_0().gap(px(8.0));
        if let Some(notice) = notice {
            body = body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(cx.theme().warning)
                    .child(notice),
            );
        }
        let Some(_tool) = tool else {
            body = body.child(section_label(pw_i18n::t("chrome.share.casting_tool"), cx));
            body = body.child(hint(&tool_help(), cx));
            body = body.child(hint(pw_i18n::t("chrome.share.tool_reads_map"), cx));
            return body.into_any_element();
        };

        body = body.child(section_label(pw_i18n::t("chrome.share.receivers"), cx));
        match &discovery {
            Discovery::Searching => {
                body = body.child(hint(pw_i18n::t("share.discovery.searching"), cx));
            }
            Discovery::Found(receivers) => {
                for (index, receiver) in receivers.iter().enumerate() {
                    body = body.child(self.receiver_row(model, index, receiver, cx));
                }
            }
            Discovery::Empty | Discovery::Failed(_) | Discovery::NotStarted => {
                body = body.child(hint(&discovery.summary(), cx));
            }
        }
        let refresh_model = model.clone();
        body = body.child(
            Button::new("pw-share-discover")
                .ghost()
                .child(chrome_text(if discovery.is_searching() {
                    pw_i18n::t("chrome.share.searching_button")
                } else {
                    pw_i18n::t("chrome.share.search_again")
                }))
                .on_click(move |_, _, cx| {
                    refresh_model.update(cx, |model, cx| model.start_discovery(cx));
                }),
        );

        body = body.child(Separator::horizontal());
        body = body.child(section_label(pw_i18n::t("chrome.share.by_address"), cx));
        body = body.child(hint(pw_i18n::t("chrome.share.multicast_hint"), cx));
        body = body.child(
            Field::new()
                .label(pw_i18n::t("chrome.share.receiver_address"))
                .description(pw_i18n::t("chrome.share.receiver_example"))
                .child(Input::new(&self.cast_address_input))
                .w_full(),
        );
        let address_model = model.clone();
        body = body.child(
            Button::new("pw-share-cast-address")
                .primary()
                .child(chrome_text(pw_i18n::t("chrome.share.cast_address")))
                .on_click(move |_, _, cx| {
                    address_model.update(cx, |model, cx| {
                        let address = model.app.share.cast_address.clone();
                        model.share_cast_address(&address, cx);
                    });
                }),
        );
        let recent = model.read(cx).app.share.recent_addresses.clone();
        if !recent.is_empty() {
            body = body.child(section_label(pw_i18n::t("chrome.share.recent"), cx));
            for (index, address) in recent.into_iter().enumerate() {
                let recent_model = model.clone();
                let target = CastTarget::at_address(&address);
                body = body.child(
                    Button::new(("pw-share-recent", index))
                        .ghost()
                        .child(chrome_text(address))
                        .on_click(move |_, _, cx| {
                            recent_model
                                .update(cx, |model, cx| model.share_cast(target.clone(), cx));
                        }),
                );
            }
        }
        body = body.child(hint(pw_i18n::t("chrome.share.tool_reads_disk"), cx));
        body.into_any_element()
    }

    fn receiver_row(
        &self,
        model: &Entity<Model>,
        index: usize,
        receiver: &CastTarget,
        cx: &App,
    ) -> AnyElement {
        let model = model.clone();
        let target = receiver.clone();
        let label = receiver.label();
        let _ = cx;
        div()
            .w_full()
            .child(
                Button::new(("pw-share-receiver", index))
                    .w_full()
                    .child(chrome_text(label))
                    .on_click(move |_, _, cx| {
                        model.update(cx, |model, cx| model.share_cast(target.clone(), cx));
                    }),
            )
            .into_any_element()
    }
}

/// The one write action and its cancel, as column actions.
///
/// Both are full width, like the panel's other primary buttons, so the label
/// has the whole column and cannot be squeezed by a second button beside it.
/// The confirm button's click takes the rule prompt before it writes, so a
/// second press cannot fire the write twice.
fn rule_action_buttons(
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    on_cancel: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(RULE_ACTION_GAP))
        .debug_selector(|| "pw-rule-actions".into())
        .child(
            Button::new("pw-share-rule-write")
                .primary()
                .w_full()
                .child(chrome_text(pw_i18n::t("chrome.share.write_rule")))
                .tooltip(pw_i18n::t("chrome.share.write_rule.tooltip"))
                .accessibility_label(pw_i18n::t("chrome.share.write_rule.label"))
                .debug_selector(|| "pw-rule-write".into())
                .on_click(move |_, window, cx| on_confirm(window, cx)),
        )
        .child(
            Button::new("pw-share-rule-cancel")
                .ghost()
                .w_full()
                .child(chrome_text(pw_i18n::t("chrome.share.cancel")))
                .accessibility_label(pw_i18n::t("chrome.share.cancel.label"))
                .debug_selector(|| "pw-rule-cancel".into())
                .on_click(move |_, window, cx| on_cancel(window, cx)),
        )
        .into_any_element()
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
        .text_size(px(12.0))
        .text_color(cx.theme().muted_foreground)
        .child(text.to_string())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{size, TestAppContext};

    struct RuleActionsProbe;

    impl Render for RuleActionsProbe {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(SHARE_CONTENT_WIDTH))
                .debug_selector(|| "pw-rule-column".into())
                .child(rule_action_buttons(|_, _| {}, |_, _| {}))
        }
    }

    #[::core::prelude::v1::test]
    fn the_rule_confirmation_is_as_wide_as_its_column() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| cx.set_reduce_motion(true));
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| RuleActionsProbe);
        cx.simulate_resize(size(px(500.0), px(300.0)));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        let column = cx.debug_bounds("pw-rule-column").expect("the column");
        let write = cx.debug_bounds("pw-rule-write").expect("the write button");
        let cancel = cx
            .debug_bounds("pw-rule-cancel")
            .expect("the cancel button");
        assert_eq!(write.size.width, column.size.width);
        assert_eq!(write.origin.x, column.origin.x);

        // The label is not clipped: its shaped width plus the button's
        // horizontal padding fits inside the full-width button.
        let label_width = cx.update(|window, _| {
            let run = TextRun {
                len: "Write the rule".len(),
                font: window.text_style().font(),
                color: Hsla::default(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line("Write the rule".into(), px(14.0), &[run], None)
                .width()
        });
        assert!(
            write.size.width >= label_width + px(24.0),
            "the label is wider than the button: {label_width:?} in {write:?}"
        );

        // Cancel is the next full-width row, not a second narrow button
        // beside the primary.
        assert_eq!(cancel.size.width, column.size.width);
        assert!(cancel.origin.y >= write.origin.y + write.size.height);
    }
}
