//! The app's shared button and checkbox.
//!
//! The gpui-kit Button lays its label out in the button's 1.25 line box. That
//! box reserves the font's descent and leaves the visible caps about two
//! points above the row's centre; `chrome_text` tightens the box and lifts the
//! glyphs back onto the centre. The new labelled buttons talk to the kit
//! directly and bypass `chrome_text`, so they sit lower than the chrome's own
//! labels. This module is the one control every button in the shell uses: its
//! `label` is drawn through `chrome_text`, and a new button gets the centring
//! by using this `Button` instead of the kit's.
//!
//! The checkbox keeps the kit's own label path: its indicator is positioned
//! for the label's first line, and the component already measures within a
//! pixel of the text's cap band. The wrapper exists so both controls have one
//! import and a new checkbox cannot quietly reach around the shared control.

use super::chrome::chrome_text;
use super::*;
use gpui_kit::base::Placement as TooltipPlacement;
use gpui_kit::component::button::{Button as ComponentButton, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox as ComponentCheckbox;
use gpui_kit::component::{Disableable, Icon, Selectable};

/// A button whose label shares the chrome's vertical centring.
#[derive(IntoElement)]
pub(crate) struct Button {
    inner: ComponentButton,
    label: Option<SharedString>,
    accessibility_label: Option<SharedString>,
    children: Vec<AnyElement>,
}

#[allow(dead_code)] // The kit's builder surface, so a future chain compiles unchanged.
impl Button {
    pub(crate) fn new(id: impl Into<ElementId>) -> Self {
        Self {
            inner: ComponentButton::new(id),
            label: None,
            accessibility_label: None,
            children: Vec::new(),
        }
    }

    /// The visible label. Unlike the kit's `label`, this is drawn through the
    /// chrome's tight line box, so it is centred on the row's caps.
    pub(crate) fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub(crate) fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub(crate) fn outline(mut self) -> Self {
        self.inner = self.inner.outline();
        self
    }

    pub(crate) fn rounded(
        mut self,
        rounded: impl Into<gpui_kit::component::button::ButtonRounded>,
    ) -> Self {
        self.inner = self.inner.rounded(rounded);
        self
    }

    pub(crate) fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.inner = self.inner.icon(icon.into());
        self
    }

    pub(crate) fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.inner = self.inner.tooltip(tooltip);
        self
    }

    pub(crate) fn tooltip_placement(mut self, placement: TooltipPlacement) -> Self {
        self.inner = self.inner.tooltip_placement(placement);
        self
    }

    pub(crate) fn tooltip_show_delay(mut self, delay: std::time::Duration) -> Self {
        self.inner = self.inner.tooltip_show_delay(delay);
        self
    }

    pub(crate) fn loading(mut self, loading: bool) -> Self {
        self.inner = self.inner.loading(loading);
        self
    }

    pub(crate) fn compact(mut self) -> Self {
        self.inner = self.inner.compact();
        self
    }

    pub(crate) fn on_click(
        mut self,
        handler: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.inner = self.inner.on_click(handler);
        self
    }

    pub(crate) fn on_hover(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.inner = self.inner.on_hover(handler);
        self
    }

    pub(crate) fn loading_icon(mut self, icon: impl Into<Icon>) -> Self {
        self.inner = self.inner.loading_icon(icon.into());
        self
    }

    pub(crate) fn track_focus(mut self, focus_handle: &FocusHandle) -> Self {
        self.inner = self.inner.track_focus(focus_handle);
        self
    }

    pub(crate) fn aria_expanded(mut self, expanded: bool) -> Self {
        self.inner = self.inner.aria_expanded(expanded);
        self
    }

    pub(crate) fn tab_index(mut self, tab_index: isize) -> Self {
        self.inner = self.inner.tab_index(tab_index);
        self
    }

    pub(crate) fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.inner = self.inner.tab_stop(tab_stop);
        self
    }

    pub(crate) fn dropdown_caret(mut self, dropdown_caret: bool) -> Self {
        self.inner = self.inner.dropdown_caret(dropdown_caret);
        self
    }

    pub(crate) fn toggled(mut self, toggled: bool) -> Self {
        self.inner = self.inner.toggled(toggled);
        self
    }

    pub(crate) fn selected(mut self, selected: bool) -> Self {
        self.inner = self.inner.selected(selected);
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.inner = self.inner.disabled(disabled);
        self
    }
}

impl ButtonVariants for Button {
    fn with_variant(mut self, variant: gpui_kit::component::button::ButtonVariant) -> Self {
        self.inner = self.inner.with_variant(variant);
        self
    }
}

impl Selectable for Button {
    fn selected(mut self, selected: bool) -> Self {
        self.inner = Selectable::selected(self.inner, selected);
        self
    }

    fn is_selected(&self) -> bool {
        self.inner.is_selected()
    }

    fn open(mut self, open: bool) -> Self {
        self.inner = Selectable::open(self.inner, open);
        self
    }

    fn is_open(&self) -> bool {
        self.inner.is_open()
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut inner = self.inner;
        if let Some(label) = self.label.clone() {
            inner = inner.child(chrome_text(label).text_ellipsis());
        }
        for child in self.children {
            inner = inner.child(child);
        }
        if let Some(label) = self.accessibility_label.or(self.label) {
            inner = inner.accessibility_label(label);
        }
        RenderOnce::render(inner, window, cx)
    }
}

/// A checkbox that shares the shell's control import.
///
/// The kit's checkbox already lays its indicator and label out together; the
/// label path is kept so that relationship cannot drift.
#[derive(IntoElement)]
pub(crate) struct Checkbox {
    inner: ComponentCheckbox,
}

#[allow(dead_code)] // The kit's builder surface, so a future chain compiles unchanged.
impl Checkbox {
    pub(crate) fn new(id: impl Into<ElementId>) -> Self {
        Self {
            inner: ComponentCheckbox::new(id),
        }
    }

    pub(crate) fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.inner = self.inner.label(label.into());
        self
    }

    pub(crate) fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.inner = self.inner.accessibility_label(label);
        self
    }

    pub(crate) fn checked(mut self, checked: bool) -> Self {
        self.inner = self.inner.checked(checked);
        self
    }

    pub(crate) fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.inner = self.inner.indeterminate(indeterminate);
        self
    }

    pub(crate) fn on_click(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.inner = self.inner.on_click(handler);
        self
    }

    pub(crate) fn on_change(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.inner = self.inner.on_change(handler);
        self
    }

    pub(crate) fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.inner = self.inner.tab_stop(tab_stop);
        self
    }

    pub(crate) fn tab_index(mut self, tab_index: isize) -> Self {
        self.inner = self.inner.tab_index(tab_index);
        self
    }

    pub(crate) fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.inner = self.inner.tooltip(tooltip);
        self
    }

    pub(crate) fn tooltip_show_delay(mut self, delay: std::time::Duration) -> Self {
        self.inner = self.inner.tooltip_show_delay(delay);
        self
    }
}

impl Styled for Checkbox {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl InteractiveElement for Checkbox {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl ParentElement for Checkbox {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements);
    }
}

impl Disableable for Checkbox {
    fn disabled(mut self, disabled: bool) -> Self {
        self.inner = self.inner.disabled(disabled);
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        RenderOnce::render(self.inner, window, cx)
    }
}
