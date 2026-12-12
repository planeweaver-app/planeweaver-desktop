//! The one sound control: a mute toggle, a volume slider and the number.
//!
//! The Media sheet's Presentation section and the app's own player draw the
//! same row from the same application state, so a video's sound cannot read
//! one way in the sheet and another in the window. Muting and the gain are
//! view state: nothing is written, and a running decoder applies both in
//! place, so the picture keeps its place in the file.
//!
//! The slider is a canvas rather than a row of chips because it has to be a
//! real position: the pointer's x inside the painted track is the gain. It
//! registers its own pointer listeners against the track's bounds, so it
//! works in the floating player and in the 380-point sheet without either
//! surface having to hand it a page coordinate.

use super::*;

/// The painted track's width. Wide enough to hit a level by eye at 1000 × 620,
/// narrow enough that the player's time bar keeps most of the footer.
pub(crate) const SOUND_TRACK_WIDTH: f32 = 110.0;

/// The track's height, the slider's whole hit area.
const SOUND_TRACK_HEIGHT: f32 = 24.0;

/// One sound row: mute, slider, percentage.
///
/// `id` names the row's controls, so the sheet and the player can both draw
/// it without colliding in the element tree. A platform with no sound backend
/// never calls this: the caller hides the row entirely rather than drawing a
/// control that cannot work.
pub(crate) fn sound_controls(
    model: &Entity<Model>,
    id: &'static str,
    muted: bool,
    volume: f32,
    theme: &Theme,
) -> AnyElement {
    let volume = volume.clamp(0.0, 1.0);
    let percent = (volume * 100.0).round() as u32;
    let mute_label = if muted {
        pw_i18n::t("media.sound.unmute")
    } else {
        pw_i18n::t("media.sound.mute")
    };
    let mute_tooltip = if muted {
        pw_i18n::t("media.present.sound.on.tooltip")
    } else {
        pw_i18n::t("media.present.sound.off.tooltip")
    };
    let mute_icon = if muted {
        "icons/volume-x.svg"
    } else if volume <= 0.5 {
        "icons/volume-1.svg"
    } else {
        "icons/volume-2.svg"
    };
    let toggle_model = model.clone();
    let mute = Button::new(format!("{id}-mute"))
        .ghost()
        .w(px(28.0))
        .h(px(28.0))
        .icon(Icon::default().path(mute_icon).w(px(15.0)).h(px(15.0)))
        .tooltip(mute_tooltip)
        .accessibility_label(mute_label)
        .on_click(move |_, _, cx| {
            toggle_model.update(cx, |model, cx| {
                model.app.toggle_presentation_sound();
                cx.notify();
            });
        });

    div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .gap(px(6.0))
        .child(mute)
        .child(volume_slider(model, id, volume, muted, theme))
        .child(
            div()
                .debug_selector(move || format!("{id}-volume-value"))
                .min_w(px(32.0))
                .text_right()
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .font_features(tabular_figures())
                .text_color(theme.muted_foreground)
                .child(format!("{percent}%")),
        )
        .into_any_element()
}

/// Tabular figures, so a time or a percentage does not shift the row's
/// neighbours as its digits change.
pub(crate) fn tabular_figures() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]))
}

/// The volume track and its thumb, with the pointer listeners that set the
/// gain.
fn volume_slider(
    model: &Entity<Model>,
    id: &'static str,
    volume: f32,
    muted: bool,
    theme: &Theme,
) -> AnyElement {
    let level = volume.clamp(0.0, 1.0);
    let track_color = theme.border;
    let fill_color = if muted {
        theme.muted_foreground
    } else {
        theme.primary
    };
    let thumb_color = fill_color;
    let dragging = std::rc::Rc::new(std::cell::Cell::new(false));

    let down_model = model.clone();
    let up_model = model.clone();
    let lower_model = model.clone();
    let down_dragging = dragging.clone();
    let move_dragging = dragging.clone();
    let up_dragging = dragging.clone();
    let hover_color = theme.muted;
    let label = pw_i18n::t("media.sound.volume");
    let percent = (level * 100.0).round() as u64;

    div()
        .id(format!("{id}-volume"))
        .debug_selector(move || format!("{id}-volume"))
        .w(px(SOUND_TRACK_WIDTH))
        .h(px(SOUND_TRACK_HEIGHT))
        .flex_shrink_0()
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(|style| style.bg(hover_color))
        .role(gpui_kit::Role::Slider)
        .aria_label(label)
        .aria_numeric_value(level as f64 * 100.0)
        .aria_min_numeric_value(0.0)
        .aria_max_numeric_value(100.0)
        .aria_value(format!("{percent}%"))
        .on_a11y_action(gpui_kit::AccessibleAction::Increment, move |_, _, cx| {
            up_model.update(cx, |model, cx| {
                model
                    .app
                    .set_presentation_volume(model.app.presentation_volume() + 0.05);
                cx.notify();
            });
        })
        .on_a11y_action(gpui_kit::AccessibleAction::Decrement, move |_, _, cx| {
            lower_model.update(cx, |model, cx| {
                model
                    .app
                    .set_presentation_volume(model.app.presentation_volume() - 0.05);
                cx.notify();
            });
        })
        .child(
            canvas(
                |bounds, _, _| bounds,
                move |bounds, _, window, _cx| {
                    let track_height = px(4.0);
                    let top = bounds.origin.y + (bounds.size.height - track_height) * 0.5;
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(bounds.origin.x, top),
                            size: gpui_kit::size(bounds.size.width, track_height),
                        },
                        px(2.0),
                        track_color,
                        px(0.0),
                        track_color,
                        Default::default(),
                    ));
                    let filled = bounds.size.width * level;
                    if filled > px(0.0) {
                        window.paint_quad(quad(
                            Bounds {
                                origin: point(bounds.origin.x, top),
                                size: gpui_kit::size(filled, track_height),
                            },
                            px(2.0),
                            fill_color,
                            px(0.0),
                            fill_color,
                            Default::default(),
                        ));
                    }
                    let thumb = px(10.0);
                    let x = (bounds.origin.x + filled - thumb * 0.5)
                        .clamp(bounds.origin.x, bounds.origin.x + bounds.size.width - thumb);
                    window.paint_quad(quad(
                        Bounds {
                            origin: point(x, bounds.origin.y + (bounds.size.height - thumb) * 0.5),
                            size: gpui_kit::size(thumb, thumb),
                        },
                        thumb * 0.5,
                        thumb_color,
                        px(0.0),
                        thumb_color,
                        Default::default(),
                    ));

                    let set = {
                        let model = down_model.clone();
                        move |x: Pixels, cx: &mut App| {
                            let width = bounds.size.width.max(px(1.0));
                            let fraction = ((x - bounds.origin.x) / width).clamp(0.0, 1.0) as f32;
                            model.update(cx, |model, cx| {
                                model.app.set_presentation_volume(fraction);
                                cx.notify();
                            });
                        }
                    };
                    let down_set = set.clone();
                    let down = down_dragging.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                        if !phase.bubble() || event.button != MouseButton::Left {
                            return;
                        }
                        if !bounds.contains(&event.position) {
                            return;
                        }
                        down.set(true);
                        down_set(event.position.x, cx);
                    });
                    let set = set.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if !phase.bubble() || !move_dragging.get() {
                            return;
                        }
                        if event.pressed_button != Some(MouseButton::Left) {
                            return;
                        }
                        set(event.position.x, cx);
                    });
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, _| {
                        if phase.bubble() && event.button == MouseButton::Left {
                            up_dragging.set(false);
                        }
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}
