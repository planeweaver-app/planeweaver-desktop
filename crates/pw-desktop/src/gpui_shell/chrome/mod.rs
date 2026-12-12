//! The chrome's geometry, its hit areas and the panels it shows.

use super::*;

/// The floating chrome's rules.
/// The Maps sheet's card menu: the tab's 240 point surface, clamped inside
/// the window. The shell's press guard and the menu's own layer share it, so
/// a click can never land on the map through the menu.
pub(crate) const LIBRARY_MENU_SIZE: (f32, f32) = (240.0, 420.0);

/// The Media row menu: the same 240 point width as the Maps card menu and
/// the tab's own media menu. The shell's press guard and the shared layer
/// read one size, so a press cannot land on the map through it.
pub(crate) const MEDIA_MENU_SIZE: (f32, f32) = (240.0, 240.0);

const HUD_EDGE: f32 = 20.0;
const HUD_GAP: f32 = 10.0;

/// The chrome's geometry, in logical pixels. A rect is the hit area and the
/// place the element is drawn, so the two cannot disagree.
const IDENTITY_WIDTH: f32 = 340.0;
const IDENTITY_HEIGHT: f32 = 64.0;
const IDENTITY_PAD: f32 = 10.0;
const IDENTITY_GAP: f32 = 10.0;
const IDENTITY_BACK: f32 = 32.0;

const RAIL_X: f32 = HUD_EDGE;
/// The named dock: the icon, the tool's name and its keycap on one row.
const RAIL_EXPANDED_WIDTH: f32 = 216.0;
/// The collapsed dock: the same seven tools as an icon column, icons only.
/// Nothing is hidden; only the names and keycaps fold away, and the label
/// carries both.
const RAIL_ICON_WIDTH: f32 = 56.0;
const RAIL_PAD: f32 = 6.0;
const RAIL_BORDER: f32 = 1.0;
const RAIL_BUTTON: f32 = 44.0;
const RAIL_GAP: f32 = 2.0;
const RAIL_TOGGLE: f32 = 32.0;
const RAIL_COUNT: f32 = Tool::ALL.len() as f32;
/// Both dock states carry the same seven tools and the same toggle, so the
/// dock's height does not change when it narrows.
const RAIL_HEIGHT: f32 = RAIL_PAD * 2.0
    + RAIL_COUNT * RAIL_BUTTON
    + (RAIL_COUNT - 1.0) * RAIL_GAP
    + RAIL_GAP
    + RAIL_TOGGLE;

/// The six sheet buttons at their labelled width: the row's own 4 px
/// padding on each side, five 4 px gaps and 108.2 points of icon, word and
/// keycap each — 8 + 6 × 108.2 + 5 × 4 = 677.2.
const NAV_LABELS_WIDTH: f32 = 677.2;
/// The same six targets as icons only, at the dock's 44.2 px: 8 + 6 × 44.2 +
/// 5 × 4 = 293.2. Both are at least the 44 px a pointer target needs; adding
/// Characters widened the strip instead of squeezing its neighbours.
const NAV_ICONS_WIDTH: f32 = 293.2;
const NAV_HEIGHT: f32 = 48.0;
const NAV_GAP: f32 = 4.0;
/// The strip's own padding, which the toggle's vertical margin repeats so a
/// 32 px square centres in the 48 px card.
const NAV_PAD: f32 = 4.0;

/// The compact/expand control at the end of the strip: the dock's own 32 px
/// footer toggle, so the two strips teach the same gesture at the same size.
const NAV_TOGGLE: f32 = 32.0;

/// The labelled strip: the six sheet buttons at their labelled width, plus
/// the toggle and the gap before it. The toggle is a fixed square, so the
/// six words keep the points they need and adding it widens the card rather
/// than squeezing a label.
pub(crate) const NAV_LABELLED_WIDTH: f32 = NAV_LABELS_WIDTH + NAV_GAP + NAV_TOGGLE;
/// The icon strip plus the same toggle: the six 44.2 px targets keep their
/// size too.
pub(crate) const NAV_ICONS_TOTAL_WIDTH: f32 = NAV_ICONS_WIDTH + NAV_GAP + NAV_TOGGLE;

/// The smallest window that holds the labelled strip beside a view switch
/// centred on the window.
///
/// The labelled strip ends at 20 + 713.2 = 733.2, the switch's left edge is
/// `width / 2 - 122`, and the scaffold leaves 10 points between neighbours,
/// so 733.2 + 10 + 122 = 865.2 is the least half-width: 1730.4. Rounded up
/// to 1736 so the two ends never sit on the same pixel and the width stays a
/// whole number of pixels at the usual scale factors (1736 = 8 × 217).
pub(crate) const NAV_LABELLED_MIN_WIDTH: f32 = 1736.0;

/// The DM/players switch: two buttons, each with an icon and its own word.
/// 200 held the English pair and not "Vista del DM" beside "Jugadores":
/// Spanish needs 229.7 points and the second label ran onto the map. 244
/// reserves every language with a little air.
const VIEW_WIDTH: f32 = 244.0;
const VIEW_HEIGHT: f32 = 42.0;

/// One combined glance pill: the longest label, "Desactualizado · error al
/// guardar" in Spanish, plus its icon and padding. The rect is the pill's own
/// hit area, not the old pair's.
const GLANCE_WIDTH: f32 = 240.0;
const GLANCE_HEIGHT: f32 = 28.0;

const SHARE_WIDTH: f32 = 148.0;
const SHARE_HEIGHT: f32 = 36.0;
pub(crate) const SHARE_MENU_WIDTH: f32 = 380.0;

const HINT_HEIGHT: f32 = 30.0;
/// The widest the shortcut hint may get; its real width is measured from
/// the items it carries.
pub(crate) const HINT_MAX_WIDTH: f32 = 360.0;

/// The brush's preview row, shape pair and whole-map button.
const BRUSH_HEIGHT: f32 = RAIL_PAD * 2.0 + 44.0 + 8.0 + 32.0 + 8.0 + 32.0;
/// A mode tile in the Measure card. Line, Circle, Cone and Square are all
/// the same 44-point tile, laid out as a 2x2 grid.
const MEASURE_TILE_HEIGHT: f32 = 44.0;
/// The Measure tool's two mode rows and its show-to-players toggle. The
/// card is exactly its three rows, their gaps and its own padding, so the
/// card's reserved height cannot clip a row.
const MEASURE_HEIGHT: f32 =
    RAIL_PAD * 2.0 + MEASURE_TILE_HEIGHT + 8.0 + MEASURE_TILE_HEIGHT + 8.0 + 32.0;

const PANEL_WIDTH: f32 = 380.0;
pub(crate) const PANEL_INSET: f32 = 16.0;

const TOKEN_TILE: f32 = 96.0;

/// The label of a gpui-kit button, whose own label path sits the caps low.
///
/// The line box is centred as a box, but the caps inside it are not: the font
/// reserves more above its caps than below them. This measures the font's
/// ascent and cap height in the style the button resolved and moves the text
/// by half that difference, so the caps sit on the row's centre. No call site
/// adds padding of its own; `chrome_text` remains the label of the chrome's
/// own chips and segmented controls.
pub(crate) struct ButtonLabel {
    text: SharedString,
    style: StyleRefinement,
}

impl ButtonLabel {
    fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for ButtonLabel {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What the label's layout pass keeps for prepaint and paint.
pub(crate) struct ButtonLabelLayout {
    leaf: Div,
    frame: DivFrameState,
}

impl Element for ButtonLabel {
    type RequestLayoutState = ButtonLabelLayout;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        // The parent's text style is on the stack here, so the shift is
        // measured from the font and size the control actually paints.
        let shift = label_shift(window);
        let mut leaf = div()
            .debug_selector(|| "pw-shared-label".into())
            .relative()
            .top(px(shift))
            .min_w_0()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(self.text.clone());
        leaf.style().refine(&self.style);
        let (layout_id, frame) = leaf.request_layout(global_id, inspector_id, window, cx);
        (layout_id, ButtonLabelLayout { leaf, frame })
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        state.leaf.prepaint(
            global_id,
            inspector_id,
            bounds,
            &mut state.frame,
            window,
            cx,
        )
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        state.leaf.paint(
            global_id,
            inspector_id,
            bounds,
            &mut state.frame,
            prepaint,
            window,
            cx,
        );
    }
}

pub(crate) fn chrome_text(text: impl Into<SharedString>) -> Div {
    div()
        .line_height(relative(1.0))
        .min_w_0()
        .whitespace_nowrap()
        .child(text.into())
}

/// The label of the kit's checkbox.
///
/// The checkbox indicator is laid out for the component's own label column
/// and its 1.25 line box. That label's ink measured 1.5 px above the
/// indicator's centre; this moves the text down by that measured amount.
pub(crate) fn checkbox_text(text: impl Into<SharedString>) -> Div {
    div().relative().top(px(1.5)).min_w_0().child(text.into())
}

/// The label of a gpui-kit button, whose own label path sits the caps low.
pub(crate) fn chrome_button_text(text: impl Into<SharedString>) -> ButtonLabel {
    ButtonLabel::new(text)
}

/// The value carried while the Notes panel's divider is dragged.
pub(crate) struct NotesDividerDrag;

/// The empty ghost GPUI paints for the divider drag; the divider itself
/// follows the pointer, so there is nothing else to draw.
pub(crate) struct NotesDividerGhost;

impl Render for NotesDividerGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// The half of the font's above-cap space that the line box does not remove.
fn label_shift(window: &Window) -> f32 {
    let style = window.text_style();
    let rem = window.rem_size();
    let font_size = style.font_size.to_pixels(rem);
    let text_system = window.text_system();
    let font_id = text_system.resolve_font(&style.font());
    let ascent = text_system.ascent(font_id, font_size).as_f32();
    let cap = text_system.cap_height(font_id, font_size).as_f32();
    (cap - ascent) / 2.0
}

/// A rectangle in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HudRect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl HudRect {
    pub(crate) fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }
}

/// What the chrome needs to know from the application to place itself.
///
/// One value instead of six arguments: the pointer guard, every floating
/// surface and the layout tests all answer with the same facts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChromeInput {
    /// A right-hand sheet is open: Maps, Characters, Notes, Media, Tokens or
    /// document Settings.
    pub(crate) panel_open: bool,
    pub(crate) tool: Tool,
    pub(crate) rail_collapsed: bool,
    /// The DM asked the bottom strip of panel buttons for its labels. The
    /// width rule below is the floor: the drawn state is this request only
    /// while the words fit beside the centred view switch.
    pub(crate) nav_expanded: bool,
    /// The Share dropdown is open.
    pub(crate) share_open: bool,
    /// The shortcut hint's measured content width.
    pub(crate) hint_width: f32,
}

/// The whole chrome's measured layout for one window size.
#[derive(Clone, Debug)]
pub(crate) struct ChromeLayout {
    pub(crate) identity: HudRect,
    pub(crate) glance: HudRect,
    pub(crate) rail: HudRect,
    /// The rail controls for the tool in hand: the brush panel, or the
    /// Measure tool's mode button. Absent for tools that own no controls.
    /// They sit under the dock, or beside it when the window is too short
    /// for both.
    pub(crate) rail_controls: Option<HudRect>,
    /// The shortcut hint hides itself when the stage is too narrow for it
    /// and the view switch to sit side by side.
    pub(crate) hint: Option<HudRect>,
    pub(crate) nav: HudRect,
    /// Whether the strip draws its labels: the request honoured by the width
    /// floor.
    pub(crate) nav_expanded: bool,
    /// Whether the strip draws its compact/expand control.
    ///
    /// The button is hidden where the panel cannot expand: the labelled strip
    /// needs [`NAV_LABELLED_MIN_WIDTH`] to clear the centred view switch, and
    /// a press at a narrower window would change nothing on screen. The
    /// button therefore exists only where both of its faces are reachable.
    pub(crate) nav_toggle: bool,
    pub(crate) view: HudRect,
    pub(crate) share: HudRect,
    /// The Share dropdown, when open, directly under its control.
    pub(crate) share_menu: Option<HudRect>,
    pub(crate) panel: Option<HudRect>,
}

impl ChromeLayout {
    /// The drawn rectangle of one tool's row in the dock.
    ///
    /// The rail's border and padding come before the first button, and every
    /// row is [`RAIL_BUTTON`] tall with [`RAIL_GAP`] between neighbours, in
    /// both dock states. The compact dock's tool card is anchored to this
    /// top, so the card follows the tool it belongs to. Tests and the layout
    /// both read the same arithmetic.
    #[cfg(test)]
    pub(crate) fn tool_row(&self, tool: Tool) -> HudRect {
        let index = Tool::ALL
            .iter()
            .position(|candidate| *candidate == tool)
            .unwrap_or(0) as f32;
        HudRect {
            x: self.rail.x + RAIL_BORDER + RAIL_PAD,
            y: self.rail.y + RAIL_BORDER + RAIL_PAD + index * (RAIL_BUTTON + RAIL_GAP),
            width: (self.rail.width - 2.0 * (RAIL_BORDER + RAIL_PAD)).max(1.0),
            height: RAIL_BUTTON,
        }
    }

    pub(crate) fn over_chrome(&self, x: f32, y: f32) -> bool {
        if self.panel.is_some_and(|panel| panel.contains(x, y)) {
            return true;
        }
        if self.share_menu.is_some_and(|menu| menu.contains(x, y)) {
            return true;
        }
        self.identity.contains(x, y)
            || self.glance.contains(x, y)
            || self.rail.contains(x, y)
            || self
                .rail_controls
                .is_some_and(|controls| controls.contains(x, y))
            || self.hint.is_some_and(|hint| hint.contains(x, y))
            || self.nav.contains(x, y)
            || self.view.contains(x, y)
            || self.share.contains(x, y)
    }
}

/// A blend of two colours in the channels a screen actually paints.
///
/// The theme's own tokens are Hsla; mixing in hue would walk around the colour
/// wheel, so the boundary ink is mixed in sRGB, which is what a sculpted ink
/// means.
fn mix_srgb(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    let from = Rgba::from(from);
    let to = Rgba::from(to);
    Hsla::from(Rgba {
        r: from.r + (to.r - from.r) * amount,
        g: from.g + (to.g - from.g) * amount,
        b: from.b + (to.b - from.b) * amount,
        a: 1.0,
    })
}

/// WCAG 2.1 relative luminance of a colour.
fn relative_luminance(color: Hsla) -> f32 {
    fn channel(value: f32) -> f32 {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    let rgba = Rgba::from(color);
    0.2126 * channel(rgba.r) + 0.7152 * channel(rgba.g) + 0.0722 * channel(rgba.b)
}

/// The contrast ratio between two colours, 1.0 to 21.0.
pub(crate) fn contrast_ratio(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (relative_luminance(a), relative_luminance(b));
    let (lighter, darker) = if a > b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

/// The highest-contrast candidate against `background`.
///
/// Used where a control's fill is a theme token that is not guaranteed to
/// keep the token's matching foreground legible: the Share control's danger
/// fill is a translucent red, so its icon is measured against the composited
/// fill instead of the raw colour.
pub(crate) fn readable_ink(background: Hsla, candidates: [Hsla; 4]) -> Hsla {
    let mut best = candidates[0];
    let mut best_ratio = contrast_ratio(best, background);
    for candidate in candidates.into_iter().skip(1) {
        let ratio = contrast_ratio(candidate, background);
        if ratio > best_ratio {
            best = candidate;
            best_ratio = ratio;
        }
    }
    best
}

/// The ink a filled danger button's label wears.
///
/// The theme's `danger_foreground` is the pair it states for `danger_active`,
/// but the pair is not always legible: Default Dark's is a dark red on the
/// bright red the button fills with. A destructive label has to be readable,
/// so the highest-contrast token from the theme's own foreground family is
/// chosen against the fill the button actually paints — the same measured
/// approach the Share control uses, never a hand-picked colour.
pub(crate) fn danger_button_ink(theme: &Theme) -> Hsla {
    readable_ink(
        theme.danger_active,
        [
            theme.danger_foreground,
            theme.foreground,
            theme.primary_foreground,
            theme.background,
        ],
    )
}

/// The lightest boundary ink the theme's own foreground can give: the first
/// blend of it into the popover that clears 3:1.
///
/// This is deliberately not a palette. It takes the two colours a theme
/// already states and moves one toward the other until a boundary is legible,
/// so every one of the 38 themes gets an edge that belongs to it.
fn boundary_ink(theme: &Theme) -> Hsla {
    let surface = theme.popover;
    let ink = theme.foreground;
    for step in 1..=20 {
        let candidate = mix_srgb(surface, ink, step as f32 / 20.0);
        if contrast_ratio(candidate, surface) >= 3.0 {
            return candidate;
        }
    }
    ink
}

/// Raise the three boundary tokens a theme ships below 3:1.
///
/// Default Light's input border is 1.26:1 against its popover, its focus ring
/// and scrollbar thumb 2.52:1; Default Dark's are 1.48:1 and 2.27:1. DESIGN.md
/// forbids a boundary under 3:1, and no neutral in either theme's scale clears
/// it, so the tokens are raised here — in the theme, not in a component — and
/// every control that reads them follows.
pub(crate) fn apply_boundary_tokens(theme: &mut Theme) {
    let surface = theme.popover;
    let ink = boundary_ink(theme);
    let raise = |current: Hsla| {
        if contrast_ratio(current, surface) >= 3.0 {
            current
        } else {
            ink
        }
    };
    theme.input = raise(theme.input);
    theme.ring = raise(theme.ring);
    theme.scrollbar_thumb = raise(theme.scrollbar_thumb);
    theme.scrollbar_thumb_hover = raise(theme.scrollbar_thumb_hover);
}

/// The shape the product gives every theme it wears.
///
/// Applying a theme file resets its radius, shadow and focus-ring settings,
/// so this runs again after every theme change, not only at start-up.
pub(crate) fn apply_product_theme_style(theme: &mut Theme) {
    theme.radius = px(8.0);
    theme.radius_lg = px(12.0);
    theme.shadow = true;
    theme.focus_ring = true;
}

impl DmView {
    /// This frame's chrome placement, from the model's own state.
    pub(crate) fn hud_layout(&self, cx: &App) -> ChromeLayout {
        let model = self.model.read(cx);
        chrome_layout(
            model.last_logical.0,
            model.last_logical.1,
            model.chrome_input(),
        )
    }
}

/// Whether the bottom strip of panel buttons draws its labels.
///
/// The request is the DM's preference and the window is the floor: the words
/// need [`NAV_LABELLED_MIN_WIDTH`] to clear the view switch centred on the
/// window. Below it the strip keeps its five targets as icons, and the
/// toggle's tooltip says why. A request for icons asks for no room, so it is
/// always honoured.
pub(crate) fn nav_shows_labels(requested: bool, view_width: f32) -> bool {
    requested && nav_can_expand(view_width)
}

/// Whether the labelled strip fits beside the centred view switch.
///
/// This is also the condition for drawing the strip's compact/expand control:
/// where the words cannot be drawn, the button could not change the strip, so
/// it is hidden rather than offered and ignored.
pub(crate) fn nav_can_expand(view_width: f32) -> bool {
    view_width.max(0.0) >= NAV_LABELLED_MIN_WIDTH
}

pub(crate) fn chrome_layout(view_width: f32, view_height: f32, state: ChromeInput) -> ChromeLayout {
    let width = view_width.max(1.0);
    let height = view_height.max(1.0);
    let panel_open = state.panel_open;
    let tool = state.tool;
    let right_margin = HUD_EDGE
        + if panel_open {
            PANEL_WIDTH + HUD_GAP
        } else {
            0.0
        };

    // The dock narrows, it does not shorten: the same seven tools and the
    // same toggle stay in place, with the names folded away.
    let rail_width = if state.rail_collapsed {
        RAIL_ICON_WIDTH
    } else {
        RAIL_EXPANDED_WIDTH
    };
    let rail_height = RAIL_HEIGHT;
    let rail_top = HUD_EDGE + IDENTITY_HEIGHT + HUD_GAP;
    // Five labelled buttons take 565 points and the strip's own toggle 36
    // more. Beside a switch centred on the window they only fit from 1512
    // up; below that the row keeps its five targets and drops the words,
    // every button keeping its icon, its tooltip and its accessible name.
    // The DM's request is the preference; this window is the floor.
    let nav_expanded = nav_shows_labels(state.nav_expanded, width);
    let nav_toggle = nav_can_expand(width);
    let nav_width = if nav_expanded {
        NAV_LABELLED_WIDTH
    } else if nav_toggle {
        NAV_ICONS_TOTAL_WIDTH
    } else {
        // The five targets without a control that could not act.
        NAV_ICONS_WIDTH
    };
    let nav_top = height - HUD_EDGE - NAV_HEIGHT;
    // The brush and Measure controls belong to the tool in hand and keep
    // their place when the dock collapses: a compact deck still shows how
    // big the brush is. When the full seven-row dock leaves no room beneath
    // it, the controls move beside it instead of covering the navigation.
    let controls_height = if tool.uses_brush() {
        BRUSH_HEIGHT
    } else if tool == Tool::Measure {
        MEASURE_HEIGHT
    } else {
        0.0
    };
    // The compact dock is a narrow icon column, so its tool card sits beside
    // it at the dock's own top, level with the row it belongs to. Stacking it
    // under the column would leave a card wider than the dock floating below
    // it, away from the tool that owns it; the expanded dock keeps the card
    // under it whenever the height allows, as it always has. The short-window
    // fallback is the same side placement for both states.
    let controls_below = !state.rail_collapsed
        && rail_top + rail_height + HUD_GAP + controls_height <= nav_top - HUD_GAP;
    // A compact dock's card belongs to the selected tool: its top is the top
    // of that tool's row, not the top of the dock. An expanded dock keeps the
    // old under-the-rows (or beside-at-the-top) placement.
    let selected_row_top = if state.rail_collapsed {
        let index = Tool::ALL
            .iter()
            .position(|candidate| *candidate == tool)
            .unwrap_or(0) as f32;
        rail_top + RAIL_BORDER + RAIL_PAD + index * (RAIL_BUTTON + RAIL_GAP)
    } else {
        rail_top
    };
    let controls_top = if controls_below {
        rail_top + rail_height + HUD_GAP
    } else {
        selected_row_top
    };
    let controls_left = if controls_below {
        RAIL_X
    } else {
        RAIL_X + rail_width + HUD_GAP
    };

    // The bottom row reads left to right: navigation, the view switch, the
    // hint. The switch belongs to the window, not to the space left over:
    // its centre is `width / 2` in both dock states, with or without a
    // sheet, so opening a panel never moves it. The hint's width is its own
    // content, measured at the last frame, so it does not claim a fixed 360
    // points for four short items; it is the first surface to yield.
    let view_top = height - HUD_EDGE - NAV_HEIGHT + (NAV_HEIGHT - VIEW_HEIGHT) * 0.5;
    let view_x = ((width - VIEW_WIDTH) * 0.5).max(HUD_EDGE);
    let hint_width = state.hint_width.max(1.0);
    let hint_x = width - right_margin - hint_width;
    // The hint keeps its place only when it clears both the centred switch
    // and the sheet.
    let hint = (!panel_open && hint_x >= view_x + VIEW_WIDTH + HUD_GAP).then_some(HudRect {
        x: hint_x,
        y: height - HUD_EDGE - HINT_HEIGHT - (NAV_HEIGHT - HINT_HEIGHT) * 0.5,
        width: hint_width,
        height: HINT_HEIGHT,
    });

    ChromeLayout {
        identity: HudRect {
            x: HUD_EDGE,
            y: HUD_EDGE,
            width: IDENTITY_WIDTH,
            height: IDENTITY_HEIGHT,
        },
        glance: HudRect {
            x: width - right_margin - GLANCE_WIDTH,
            y: HUD_EDGE,
            width: GLANCE_WIDTH,
            height: GLANCE_HEIGHT,
        },
        rail: HudRect {
            x: RAIL_X,
            y: rail_top,
            width: rail_width,
            height: rail_height,
        },
        rail_controls: (controls_height > 0.0).then_some(HudRect {
            x: controls_left,
            y: controls_top,
            width: RAIL_EXPANDED_WIDTH,
            height: controls_height,
        }),
        hint,
        nav: HudRect {
            x: HUD_EDGE,
            y: nav_top,
            width: nav_width,
            height: NAV_HEIGHT,
        },
        nav_expanded,
        nav_toggle,
        view: HudRect {
            x: view_x,
            y: view_top,
            width: VIEW_WIDTH,
            height: VIEW_HEIGHT,
        },
        share: HudRect {
            x: width - right_margin - SHARE_WIDTH,
            y: HUD_EDGE + GLANCE_HEIGHT + HUD_GAP,
            width: SHARE_WIDTH,
            height: SHARE_HEIGHT,
        },
        share_menu: state.share_open.then(|| {
            let top = HUD_EDGE + GLANCE_HEIGHT + HUD_GAP + SHARE_HEIGHT + HUD_GAP;
            // The popover stops above the bottom row, so the view switch and
            // the hint keep their place instead of being covered.
            let bottom = (nav_top - HUD_GAP).max(top + 120.0);
            // It is anchored to its control's right edge, but never laid
            // over the dock: with a sheet open, the stage between the dock
            // and the sheet is narrower than 380, so the card narrows to
            // that stage instead of covering either neighbour. When the
            // tool's own controls sit in that stage (the brush card beside a
            // collapsed dock at the minimum window), the card starts to
            // their right, so the DM can still paint and adjust the brush
            // with the picker open.
            let right = width - right_margin;
            let rail_right = RAIL_X + rail_width;
            let mut min_x = rail_right + HUD_GAP;
            let mut menu_width = SHARE_MENU_WIDTH.min((right - min_x).max(1.0));
            if controls_height > 0.0 {
                let controls = HudRect {
                    x: controls_left,
                    y: controls_top,
                    width: RAIL_EXPANDED_WIDTH,
                    height: controls_height,
                };
                let x = right - menu_width;
                let overlaps_x = x < controls.x + controls.width + HUD_GAP;
                let overlaps_y = top < controls.y + controls.height + HUD_GAP;
                if overlaps_x && overlaps_y {
                    let clear = controls.x + controls.width + HUD_GAP;
                    if right - clear >= 240.0 {
                        min_x = clear;
                        menu_width = (right - min_x).max(1.0);
                    }
                }
            }
            let menu_width = SHARE_MENU_WIDTH.min(menu_width.max(1.0));
            HudRect {
                x: right - menu_width,
                y: top,
                width: menu_width,
                height: (bottom - top).max(1.0),
            }
        }),
        panel: panel_open.then(|| HudRect {
            x: width - PANEL_INSET - PANEL_WIDTH,
            y: PANEL_INSET,
            width: PANEL_WIDTH,
            height: (height - 2.0 * PANEL_INSET).max(1.0),
        }),
    }
}

pub(crate) fn over_chrome(
    x: f32,
    y: f32,
    view_width: f32,
    view_height: f32,
    state: ChromeInput,
) -> bool {
    chrome_layout(view_width, view_height, state).over_chrome(x, y)
}

/// Whether a press at this logical point belongs to the map.
///
/// `mouse_down` returns before `begin_tool` when this is false, so a press
/// on the rail, the nav, a pill or an open sheet never paints the fog. The
/// rule has one home so its test can ask the same question the shell does.
pub(crate) fn press_reaches_map(
    x: f32,
    y: f32,
    view_width: f32,
    view_height: f32,
    state: ChromeInput,
) -> bool {
    !over_chrome(x, y, view_width, view_height, state)
}

/// The panels, as the shell names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Panel {
    Library,
    Characters,
    Notes,
    Media,
    Tokens,
    Settings,
}

/// The right-hand sheet the application has open, if any.
///
/// Share is deliberately absent: it is a popover under its own control, so
/// it can be open beside a sheet and neither one owns the other's lifetime.
pub(crate) fn panel_of(app: &crate::App) -> Option<Panel> {
    if app.library_open {
        Some(Panel::Library)
    } else if app.characters_open {
        Some(Panel::Characters)
    } else if app.notes_open {
        Some(Panel::Notes)
    } else if app.media_open {
        Some(Panel::Media)
    } else if app.tokens_open {
        Some(Panel::Tokens)
    } else if app.settings_open {
        Some(Panel::Settings)
    } else {
        None
    }
}

mod accent;
mod character;
mod characters;
mod chip;
mod library;
mod media;
mod menu;
pub(crate) mod navigation;
mod notes;
mod overlay;
mod panel;

pub(crate) use accent::{
    apply_accent, fit_accent, hex_from_hsla, hsla_from_hex, AccentFit, ACCENT_PRESETS,
};

#[cfg(test)]
pub(crate) use panel::PANEL_SWITCH_CLEARANCE;
pub(crate) use panel::{
    panel_empty, panel_footer, panel_hint, panel_row, panel_section, panel_status, StatusTone,
    PANEL_FIELD_WIDTH, PANEL_SECTION_GAP,
};
pub(crate) mod pills;
mod rail;
mod ruler;
mod settings;
mod share;
mod tokens;

pub(crate) use media::angle_text;
pub(crate) use menu::ContextMenu;
pub(crate) use navigation::apply_view_segment_press;
pub(crate) use settings::{
    apply_appearance_to_theme, effective_accent, load_shipped_themes, SettingsField,
};
pub(crate) use tokens::{cells_text, hsla_from_token_color, token_color_from_hsla};

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    /// The boundaries DESIGN.md forbids below 3:1, measured as the theme ships
    /// them. The numbers are the finding, not a guess: Default Light's input
    /// border is 1.26:1 on its popover and its ring 2.52:1; Default Dark's
    /// input border is 1.48:1 and its thumb 2.27:1. No neutral in either scale
    /// reaches 3:1, which is why the tokens are raised from the theme's own
    /// foreground instead of being re-picked by hand.
    /// A destructive button's label is measured against the fill it paints,
    /// never taken from the theme's matching token: Default Dark's
    /// `danger_foreground` is a dark red on `danger_active`'s bright red.
    #[::core::prelude::v1::test]
    fn a_danger_button_s_label_is_legible_on_its_fill() {
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let ink = danger_button_ink(theme);
                let ratio = contrast_ratio(ink, theme.danger_active);
                assert!(
                    ratio >= 4.5,
                    "{mode:?}: the danger label is {ratio:.2}:1 on its fill"
                );
            }
        });
    }

    #[::core::prelude::v1::test]
    fn the_shipped_theme_boundaries_are_below_three_to_one() {
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                Theme::change(mode, None, cx);
                let theme = cx.theme();
                let surface = theme.popover;
                let input = contrast_ratio(theme.input, surface);
                let thumb = contrast_ratio(theme.scrollbar_thumb, surface);
                assert!(
                    input < 3.0,
                    "{mode:?}: the shipped input border is already {input:.2}:1"
                );
                assert!(
                    thumb < 3.0,
                    "{mode:?}: the shipped scrollbar thumb is already {thumb:.2}:1"
                );
            }
            // The light theme's ring fails too; the dark one's neutral-500
            // already clears 3:1, so `apply_boundary_tokens` leaves it alone.
            Theme::change(ThemeMode::Light, None, cx);
            let light = cx.theme();
            assert!(contrast_ratio(light.ring, light.popover) < 3.0);
            Theme::change(ThemeMode::Dark, None, cx);
            let dark = cx.theme();
            assert!(
                contrast_ratio(dark.ring, dark.popover) >= 3.0,
                "the dark ring is the one boundary the theme already gets right"
            );
        });
    }

    /// Every theme gpui-kit ships, after the boundary tokens are raised: the
    /// input border, the focus ring and the scrollbar thumb clear 3:1 against
    /// that theme's own popover.
    #[::core::prelude::v1::test]
    fn every_theme_gets_boundaries_that_clear_three_to_one() {
        let app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        app_cx.update(|cx| {
            load_shipped_themes(cx);
            let themes: Vec<_> = ThemeRegistry::global(cx)
                .sorted_themes()
                .into_iter()
                .map(|theme| (theme.name.clone(), Rc::clone(theme)))
                .collect();
            assert_eq!(themes.len(), 38, "every theme gpui-kit ships is loaded");
            for (name, config) in themes {
                Theme::update(cx, |theme| theme.apply_config(&config));
                Theme::update(cx, apply_boundary_tokens);
                let theme = cx.theme();
                let surface = theme.popover;
                for (label, token) in [
                    ("input border", theme.input),
                    ("focus ring", theme.ring),
                    ("scrollbar thumb", theme.scrollbar_thumb),
                    ("scrollbar thumb hover", theme.scrollbar_thumb_hover),
                ] {
                    let ratio = contrast_ratio(token, surface);
                    assert!(
                        ratio >= 3.0,
                        "{name}: {label} is {ratio:.2}:1 against its popover"
                    );
                }
            }
        });
    }
}
