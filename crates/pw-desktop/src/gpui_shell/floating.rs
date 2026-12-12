//! Dragging the app's floating cards by their own chrome.
//!
//! The note window and the media window are cards laid out over the app, not
//! operating-system windows. They move by an internal origin: the pointer's
//! delta from the press is added to the origin the card had when the drag
//! began, and the result is clamped to the app window. Nothing here asks the
//! compositor to move the app window itself.
//!
//! The gesture is GPUI's drag and drop machinery, not `on_mouse_move`: a card
//! is an occluding surface, so a move handler on an ancestor is never hovered
//! while the pointer is over the card, and a handler on the card itself stops
//! hearing the pointer as soon as it leaves the card. `on_drag` starts the
//! gesture and `on_drag_move` receives every move until the release, wherever
//! the pointer is.

use super::*;

/// Which floating card a drag belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FloatingCard {
    /// The start screen's floating note window.
    Note,
    /// The app's media window.
    Media,
}

/// The value GPUI's drag gesture carries. Only the type is used: the card and
/// the press are recorded in [`FloatingDrag`] by the handle's mouse-down.
pub(crate) struct CardDrag;

/// The tiny view GPUI paints under the pointer while a card is dragged. The
/// card already follows the pointer, so the ghost is empty.
pub(crate) struct DragGhost;

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A floating-card drag in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FloatingDrag {
    /// Which card the pointer grabbed.
    pub(crate) card: FloatingCard,
    /// The pointer position when the press landed.
    pub(crate) pointer: (f32, f32),
    /// The card's top-left corner at that moment.
    pub(crate) origin: (f32, f32),
}

impl FloatingDrag {
    /// Where the card goes for a pointer at `pointer`, kept inside the window.
    pub(crate) fn moved(
        self,
        pointer: (f32, f32),
        size: (f32, f32),
        window: (f32, f32),
    ) -> (f32, f32) {
        let proposed = (
            self.origin.0 + pointer.0 - self.pointer.0,
            self.origin.1 + pointer.1 - self.pointer.1,
        );
        clamp_origin(proposed, size, window)
    }
}

/// Keep a card fully inside the window. A card wider or taller than the
/// window is pinned to the top left rather than pushed off an edge.
pub(crate) fn clamp_origin(origin: (f32, f32), size: (f32, f32), window: (f32, f32)) -> (f32, f32) {
    (
        origin.0.clamp(0.0, (window.0 - size.0).max(0.0)),
        origin.1.clamp(0.0, (window.1 - size.1).max(0.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn a_drag_follows_the_pointer_from_the_press() {
        let drag = FloatingDrag {
            card: FloatingCard::Note,
            pointer: (300.0, 200.0),
            origin: (260.0, 100.0),
        };
        // Down and to the right by the same delta the pointer moved.
        assert_eq!(
            drag.moved((340.0, 240.0), (760.0, 520.0), (1280.0, 720.0)),
            (300.0, 140.0)
        );
        // Back the other way.
        assert_eq!(
            drag.moved((260.0, 170.0), (760.0, 520.0), (1280.0, 720.0)),
            (220.0, 70.0)
        );
    }

    #[::core::prelude::v1::test]
    fn a_drag_is_clamped_to_the_window() {
        let drag = FloatingDrag {
            card: FloatingCard::Media,
            pointer: (400.0, 300.0),
            origin: (210.0, 80.0),
        };
        assert_eq!(
            drag.moved((-10_000.0, -10_000.0), (860.0, 560.0), (1280.0, 720.0)),
            (0.0, 0.0)
        );
        assert_eq!(
            drag.moved((10_000.0, 10_000.0), (860.0, 560.0), (1280.0, 720.0)),
            (420.0, 160.0)
        );
    }

    #[::core::prelude::v1::test]
    fn a_card_bigger_than_the_window_pins_to_the_top_left() {
        assert_eq!(
            clamp_origin((40.0, 60.0), (1000.0, 800.0), (800.0, 600.0)),
            (0.0, 0.0)
        );
    }

    // The real gesture: an occluding card whose chrome starts GPUI's drag
    // and a root that hears every move of it. This is the wiring the note and
    // media windows use, proven headlessly.
    mod gesture {
        use super::*;
        use gpui_kit::{point, size, Modifiers, MouseButton, TestAppContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        struct CardProbe {
            drag: Rc<RefCell<Option<FloatingDrag>>>,
            moved: Rc<RefCell<Option<(f32, f32)>>>,
        }

        impl Render for CardProbe {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut Context<Self>,
            ) -> impl IntoElement {
                let drag = self.drag.clone();
                let moved = self.moved.clone();
                let down = self.drag.clone();
                div()
                    .size_full()
                    .relative()
                    .on_drag_move::<CardDrag>(move |event, _window, _cx| {
                        let pointer = (
                            event.event.position.x.as_f32(),
                            event.event.position.y.as_f32(),
                        );
                        let mut state = drag.borrow_mut();
                        if let Some(current) = *state {
                            let origin = current.moved(pointer, (180.0, 100.0), (800.0, 600.0));
                            *state = Some(FloatingDrag { origin, ..current });
                            *moved.borrow_mut() = Some(origin);
                        }
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px(100.0))
                            .top(px(100.0))
                            .w(px(180.0))
                            .h(px(100.0))
                            .occlude()
                            .child(
                                div()
                                    .id("pw-probe-handle")
                                    .w_full()
                                    .h(px(30.0))
                                    .on_mouse_down(MouseButton::Left, move |event, _, _| {
                                        *down.borrow_mut() = Some(FloatingDrag {
                                            card: FloatingCard::Note,
                                            pointer: (
                                                event.position.x.as_f32(),
                                                event.position.y.as_f32(),
                                            ),
                                            origin: (100.0, 100.0),
                                        });
                                    })
                                    .on_drag(CardDrag, |_, _, _, cx| cx.new(|_| DragGhost)),
                            ),
                    )
            }
        }

        #[::core::prelude::v1::test]
        fn the_root_hears_a_drag_started_on_an_occluding_card() {
            let mut app_cx = TestAppContext::single();
            app_cx.update(gpui_kit::init);
            let drag = Rc::new(RefCell::new(None));
            let moved = Rc::new(RefCell::new(None));
            let (_view, cx) = app_cx.add_window_view({
                let drag = drag.clone();
                let moved = moved.clone();
                move |_window, _cx| CardProbe { drag, moved }
            });
            cx.simulate_resize(size(px(800.0), px(600.0)));
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
            });

            let start = point(px(150.0), px(110.0));
            let outside = point(px(350.0), px(310.0));
            cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
            // The first move crosses the drag threshold; the second is the
            // move that must reach the root even though the pointer has left
            // the card's occluding surface.
            cx.simulate_mouse_move(
                point(px(220.0), px(180.0)),
                Some(MouseButton::Left),
                Modifiers::default(),
            );
            cx.simulate_mouse_move(outside, Some(MouseButton::Left), Modifiers::default());
            assert_eq!(
                *moved.borrow(),
                Some((300.0, 300.0)),
                "the card followed the pointer outside its own bounds"
            );
            cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
        }
    }
}
