//! The identity card: the map's name and its size.

use super::*;

/// Leave the editor for the campaign start screen without rebuilding the
/// window.
///
/// Autosave owns the disk: the pending write keeps the timer the edit armed
/// and this function only changes the screen. Reusing the home state that is
/// already in memory is what keeps the return fast; a run that was started
/// directly on a map has no home state yet and pays the first library scan.
pub(crate) fn return_to_home(app: &mut crate::App) {
    if app.home.is_some() {
        app.screen = crate::Screen::Home;
        app.close_panels();
    } else {
        app.open_home();
    }
    // The campaign whose map the DM was painting stays open, so coming back
    // lands on the project rather than on a bare list.
    let campaign_path = app
        .library_campaign
        .as_ref()
        .map(|campaign| campaign.path.clone());
    if let Some(path) = campaign_path {
        app.home_open_campaign_path(&path);
    }
    let map_path = app.map_path.clone();
    if let Some(path) = map_path {
        app.home_select_path(&path);
    }
}

/// The card's one row: the back control, then the name and resolution.
///
/// The text column is the only flexible item. It takes the card's width after
/// its padding, the 32-point back control and the one gap between them. The
/// brand tile that used to sit between the two was 42 points plus a gap, so
/// removing it gives the name those 52 points back; the column still
/// truncates rather than clipping the card.
fn identity_row(
    name: String,
    meta: String,
    icon: Option<CampaignMark>,
    back: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(IDENTITY_GAP))
        .px(px(IDENTITY_PAD))
        .child(back)
        .when_some(icon, |row, icon| {
            row.child(
                div()
                    .w(px(32.0))
                    .h(px(32.0))
                    .flex_shrink_0()
                    .rounded(px(6.0))
                    .overflow_hidden()
                    .bg(cx.theme().muted)
                    .border_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .debug_selector(|| "pw-identity-icon".into())
                    .child(campaign_mark_element(
                        icon,
                        cx.theme().muted_foreground,
                        18.0,
                    )),
            )
        })
        .child(
            div()
                .flex()
                .flex_1()
                .flex_col()
                .min_w_0()
                .justify_center()
                .gap(px(2.0))
                .debug_selector(|| "pw-identity-text".into())
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .truncate()
                        .debug_selector(|| "pw-identity-name".into())
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(cx.theme().muted_foreground)
                        .truncate()
                        .child(meta),
                ),
        )
}

/// The fog's resolution inside the identity card's one meta line.
///
/// The map's size beside it is written `2100 × 1400`; a non-square fog has to
/// use the same sign with the same spaces, or one line carries two spellings
/// of `×`. A square fog keeps the compact `4096²`.
fn fog_label(columns: u32, rows: u32) -> String {
    if columns == rows {
        format!("{columns}²")
    } else {
        format!("{columns} × {rows}")
    }
}

impl DmView {
    pub(crate) fn identity_chip(&mut self, model: &Entity<Model>, cx: &App) -> AnyElement {
        let (name, meta) = {
            let model = model.read(cx);
            let (width, height) = model.app.document.size();
            let (columns, rows) = model.app.document.fog_resolution();
            let fog = fog_label(columns, rows);
            (
                model.app.document.name.clone(),
                pw_i18n::t_args(
                    "chrome.identity.meta",
                    &[
                        ("width", &format!("{width:.0}")),
                        ("height", &format!("{height:.0}")),
                        ("fog", &fog),
                    ],
                ),
            )
        };
        let icon_path = model
            .read(cx)
            .app
            .library_campaign
            .as_ref()
            .and_then(pw_app::home::icon_file);
        let icon = icon_path.and_then(|path| self.campaign_mark(&path, cx));
        let layout = self.hud_layout(cx);
        let home_model = model.clone();
        let back = Button::new("pw-home")
            .ghost()
            .w(px(IDENTITY_BACK))
            .h(px(IDENTITY_BACK))
            .flex_shrink_0()
            .icon(
                Icon::default()
                    .path("icons/arrow-left.svg")
                    .w(px(16.0))
                    .h(px(16.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .tooltip(pw_i18n::t("chrome.identity.back.tooltip"))
            .accessibility_label(pw_i18n::t("chrome.identity.back.label"))
            .on_click(move |_, _, cx| {
                home_model.update(cx, |model, cx| {
                    // The write is already on its own timer; going home must
                    // not wait for it.
                    return_to_home(&mut model.app);
                    cx.notify();
                });
            });

        div()
            .absolute()
            .left(px(layout.identity.x))
            .top(px(layout.identity.y))
            .w(px(layout.identity.width))
            .h(px(layout.identity.height))
            .rounded(px(12.0))
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_md()
            .flex()
            .flex_col()
            .justify_center()
            .child(identity_row(name, meta, icon, back, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{size, TestAppContext};

    struct IdentityProbe;

    impl Render for IdentityProbe {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(IDENTITY_WIDTH))
                .h(px(IDENTITY_HEIGHT))
                .debug_selector(|| "pw-identity-card".into())
                .flex()
                .flex_col()
                .justify_center()
                .child(identity_row(
                    "The Sunken Cathedral of Saint Veyra".to_string(),
                    "2100 × 1400 · fog 2100 × 1400".to_string(),
                    None,
                    div().debug_selector(|| "pw-identity-back".into()).child(
                        Button::new("pw-probe-back")
                            .ghost()
                            .w(px(IDENTITY_BACK))
                            .h(px(IDENTITY_BACK)),
                    ),
                    cx,
                ))
        }
    }

    #[::core::prelude::v1::test]
    fn the_meta_line_spells_its_sign_one_way() {
        assert_eq!(fog_label(2100, 1400), "2100 × 1400");
        assert_eq!(fog_label(4096, 4096), "4096²");
    }

    #[::core::prelude::v1::test]
    fn the_name_gets_the_brand_tile_s_width() {
        let mut app_cx = TestAppContext::single();
        app_cx.update(gpui_kit::init);
        let (_view, cx) = app_cx.add_window_view(|_window, _cx| IdentityProbe);
        cx.simulate_resize(size(px(400.0), px(100.0)));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        let card = cx.debug_bounds("pw-identity-card").expect("the card");
        let back = cx.debug_bounds("pw-identity-back").expect("the back");
        let text = cx
            .debug_bounds("pw-identity-text")
            .expect("the text column");
        let name = cx.debug_bounds("pw-identity-name").expect("the name");

        // 340 card - 2*10 padding - 32 back - 10 gap.
        let expected = IDENTITY_WIDTH - 2.0 * IDENTITY_PAD - IDENTITY_BACK - IDENTITY_GAP;
        assert!(
            (text.size.width.as_f32() - expected).abs() <= 0.5,
            "the text column is {:?}, expected {expected}",
            text.size.width
        );
        assert!(
            text.right() <= card.right() + px(0.5),
            "the text column overflows the card: {text:?} in {card:?}"
        );
        assert!(
            (text.left() - (back.right() + px(IDENTITY_GAP))).abs() <= px(0.5),
            "the gap between the back control and the text moved"
        );
        assert!(
            name.size.width.as_f32() <= text.size.width.as_f32() + 0.5,
            "a long name is truncated inside the column, not clipped by the card"
        );
        // The 42-point tile plus its gap is the width the name gained back.
        assert!(
            expected >= 278.0,
            "the name has {expected} points, less than the 278 the tile freed"
        );
    }

    fn editor() -> crate::App {
        crate::App::new(crate::Args {
            image: None,
            grid: 70,
            maps: Vec::new(),
            player_view: false,
            player_window: false,
            dump: None,
            list_extensions: None,
            token_image: None,
            list_displays: false,
            capture: None,
        })
    }

    #[::core::prelude::v1::test]
    fn a_failed_save_is_reported_but_does_not_block_the_back_control() {
        let mut app = editor();
        // The save is no longer part of going home; a failed write is a
        // visible error, not a synchronous gate.
        app.session = Some(std::path::PathBuf::from(
            "/proc/planeweaver-save-test/session.json",
        ));
        app.save_session();
        assert!(app.save_failed());
        return_to_home(&mut app);
        assert!(app.is_home(), "the start screen opened");
        assert!(app.save_failed(), "the error is still visible");
    }

    #[::core::prelude::v1::test]
    #[ignore]
    fn back_to_home_latency() {
        use pw_core::fog::FogGrid;
        use pw_core::hlc::Hlc;

        let mut app = editor();
        // The maintainer's path is start screen -> map -> back. Priming the
        // home state first is what that looks like.
        app.open_home();
        app.screen = crate::Screen::Editor;
        app.document.fog = FogGrid::new(4096, 4096);
        app.document.fog.reveal_all(Hlc::new(1, 0, [0; 16]));
        let directory =
            std::env::temp_dir().join(format!("planeweaver-back-latency-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&directory);
        app.session = Some(directory.join("session.json"));

        let started = std::time::Instant::now();
        return_to_home(&mut app);
        eprintln!(
            "back to home screen (home state reused): {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );

        app.screen = crate::Screen::Editor;
        let started = std::time::Instant::now();
        return_to_home(&mut app);
        eprintln!(
            "back to home screen again: {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );

        // A run that started directly on a map has no home state to reuse;
        // this is the remaining first-scan cost, measured rather than hidden.
        app.home = None;
        app.screen = crate::Screen::Editor;
        let started = std::time::Instant::now();
        return_to_home(&mut app);
        eprintln!(
            "back to home with no home state (first scan): {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );

        // The remaining UI cost of autosave is the snapshot clone; the JSON
        // and the write are on the background executor.
        app.screen = crate::Screen::Editor;
        let started = std::time::Instant::now();
        let _snapshot = app.begin_background_save();
        eprintln!(
            "autosave snapshot clone (4M fog): {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[::core::prelude::v1::test]
    fn going_home_reopens_the_campaign_the_map_came_from() {
        let directory =
            std::env::temp_dir().join(format!("planeweaver-home-campaign-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        let root = directory.join("campaigns");
        std::fs::create_dir_all(root.join("Hollow King/maps")).expect("a campaign");
        image::RgbaImage::from_raw(2, 2, vec![90; 16])
            .expect("an image")
            .save(root.join("Hollow King/maps/crypt.png"))
            .expect("the map file");

        let mut app = editor();
        app.open_home_with(pw_store::library::CampaignLibrary::new(
            vec![root.clone()],
            directory.join("thumbs"),
        ));
        assert!(app.home_open_campaign(0), "the campaign opens");
        app.open_home_map().expect("the map opens");
        assert_eq!(app.screen, crate::Screen::Editor);

        return_to_home(&mut app);
        let home = app.home().expect("the start screen");
        assert!(home.is_campaign_open(), "the project came back open");
        assert_eq!(
            home.opened_campaign()
                .map(|campaign| campaign.name.as_str()),
            Some("Hollow King")
        );
        assert_eq!(home.section(), crate::HomeSection::Maps);
        assert_eq!(
            home.selected().map(|map| map.name.as_str()),
            Some("crypt"),
            "the map the DM left is the one selected"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[::core::prelude::v1::test]
    fn going_home_reuses_the_home_state_instead_of_scanning_again() {
        let mut app = editor();
        let directory =
            std::env::temp_dir().join(format!("planeweaver-home-reuse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a temporary campaign root");
        app.open_home_with(pw_store::library::CampaignLibrary::new(
            vec![directory.clone()],
            directory.join("thumbs"),
        ));
        let before = app.home.as_ref().map(|home| home as *const _);
        app.screen = crate::Screen::Editor;
        return_to_home(&mut app);
        let after = app.home.as_ref().map(|home| home as *const _);
        assert!(app.is_home());
        assert_eq!(before, after, "the home state was reused, not rescanned");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[::core::prelude::v1::test]
    fn going_home_leaves_the_editor_state_in_place() {
        let mut app = editor();
        let name = app.document.name.clone();
        let size = app.document.size();
        let fog = app.document.fog_resolution();
        let directory =
            std::env::temp_dir().join(format!("planeweaver-home-control-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a temporary campaign root");
        app.open_home_with(pw_store::library::CampaignLibrary::new(
            vec![directory.clone()],
            directory.join("thumbs"),
        ));
        assert!(app.is_home(), "the start screen is showing");
        assert_eq!(app.document.name, name, "the editor's map is still there");
        assert_eq!(app.document.size(), size);
        assert_eq!(app.document.fog_resolution(), fog);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
