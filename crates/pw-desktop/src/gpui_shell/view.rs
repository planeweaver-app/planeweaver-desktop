//! The DM's window: the view state, the inputs it owns and its frame.

use super::floating::{FloatingCard, FloatingDrag};
use super::*;

// ---------------------------------------------------------------------------
// The DM's window

/// The start screen's modal, as the view tracks it for focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HomeModalShown {
    Form,
    Fallback,
    Confirm,
    Rename,
    ItemRename,
    IconPicker,
}

/// The two files a campaign icon can be: a chosen image, decoded once, or a
/// vendored preset SVG, whose bytes the theme tints with `currentColor`.
#[derive(Clone)]
pub(crate) enum CampaignMark {
    Image(Arc<RenderImage>),
    Svg(Arc<[u8]>),
}

/// The inside of a campaign's icon tile: a chosen image covers the tile, a
/// preset SVG sits centred on the theme's ink at the row's icon size.
pub(crate) fn campaign_mark_element(mark: CampaignMark, ink: Hsla, size: f32) -> AnyElement {
    match mark {
        CampaignMark::Image(image) => img(ImageSource::Render(image))
            .object_fit(ObjectFit::Cover)
            .size_full()
            .into_any_element(),
        CampaignMark::Svg(bytes) => Icon::default()
            .data(&bytes)
            .w(px(size))
            .h(px(size))
            .text_color(ink)
            .into_any_element(),
    }
}

/// A character portrait, drawn as a circle in the one place all three
/// character surfaces build it.
///
/// This GPUI version paints an image's corners from the image's own
/// `corner_radii`; a parent's `overflow_hidden` clips its background and
/// border but not the image it contains. The radius therefore belongs on the
/// `img` as well, and it is the same radius as the tile's, so the photo
/// cannot show a square corner inside a round frame.
pub(crate) fn character_portrait_tile(
    image: Option<Arc<RenderImage>>,
    initials: &str,
    size: f32,
    text_size: f32,
    weight: FontWeight,
    text_color: Hsla,
    theme: &Theme,
) -> AnyElement {
    let radius = px(size / 2.0);
    let mut tile = div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded(radius)
        .overflow_hidden()
        .bg(theme.muted)
        .border_1()
        .border_color(theme.border)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(text_size))
        .font_weight(weight)
        .text_color(text_color);
    match image {
        Some(image) => {
            tile = tile.child(
                img(ImageSource::Render(image))
                    .object_fit(ObjectFit::Cover)
                    .size_full()
                    .rounded(radius),
            );
        }
        None => {
            tile = tile.child(initials.to_string());
        }
    }
    tile.into_any_element()
}

/// A campaign preset SVG's bytes and the file stamp they were read at.
pub(crate) type CampaignSvg = (Option<std::time::SystemTime>, Option<Arc<[u8]>>);

pub(crate) struct DmView {
    pub(crate) model: Entity<Model>,
    pub(crate) focus: FocusHandle,
    pub(crate) renderer: Renderer,
    /// The bridge the map crosses to reach GPUI: a BGRA target, a reused
    /// readback buffer, and no per-frame swap.
    pub(crate) present: PresentPath,
    pub(crate) image: Option<Arc<RenderImage>>,
    pub(crate) recent_images: VecDeque<Arc<RenderImage>>,
    /// The product mark, decoded once from the light tile.
    pub(crate) brand: Option<Arc<RenderImage>>,
    pub(crate) fitted: bool,
    pub(crate) last_size: Option<(u32, u32)>,
    /// The proof hook: keep the whole map fitted while the driver resizes
    /// the window before it takes the picture. Off in an ordinary run, where
    /// a resize leaves the camera where the DM put it.
    pub(crate) fit_on_resize: bool,
    /// A proof zoom applied after every fit, so a capture can show a token's
    /// art at a legible size without driving the camera by hand.
    pub(crate) proof_zoom: Option<f32>,
    /// The token gallery's decoded thumbnails, keyed by file name.
    pub(crate) thumbs: HashMap<String, Arc<RenderImage>>,
    pub(crate) thumbs_panel: Option<Panel>,
    /// The start screen's decoded map previews, keyed by the map's own path.
    ///
    /// The PNG is the library's 320 px cache, not the map: a card decodes a
    /// few kilobytes, and `None` remembers a preview that will not decode so
    /// the frame does not try it again.
    pub(crate) home_thumbs: HashMap<std::path::PathBuf, Option<Arc<RenderImage>>>,
    /// The Media tab's and panel's decoded thumbnails, keyed by the item's
    /// path, size and stamp. `None` remembers a preview that will not decode,
    /// so the frame does not try it again; the size and stamp keep a deleted
    /// or replaced file from being served its old picture.
    pub(crate) media_thumbs:
        HashMap<(std::path::PathBuf, u64, Option<std::time::SystemTime>), Option<Arc<RenderImage>>>,
    /// The app's own media window state, when an item is open in this window.
    pub(crate) media_play: Option<crate::gpui_shell::media_view::MediaPlay>,
    /// Whether the media window fills the app window. The note window's
    /// maximize is the same view state; zoom and playback live in the app.
    pub(crate) media_maximized: bool,
    /// Where the media window was left after a drag, in app-window
    /// coordinates. `None` is the centred rectangle. A restored window keeps
    /// it; a maximized one ignores it.
    pub(crate) media_position: Option<(f32, f32)>,
    /// The floating note window's own origin after a drag, on the same terms
    /// as [`Self::media_position`].
    pub(crate) note_position: Option<(f32, f32)>,
    /// The card drag in progress, if the pointer is dragging chrome.
    pub(crate) floating_drag: Option<FloatingDrag>,
    /// The presentation the DM's own preview is drawing. The players' window
    /// has its own, and both use one type so they cannot disagree about the
    /// angle, the letterbox or the sound.
    pub(crate) presentation: PresentationSurface,
    /// Whether the preview's decoder asked for another frame on the last
    /// draw, which is how a video keeps presenting while it plays.
    pub(crate) presentation_animating: bool,
    /// A presentation the DM's preview could not draw: the item's name and
    /// the sentence, for the Media sheet. It is taken by the render, which
    /// is where the model can be changed.
    pub(crate) presentation_error: Option<(String, String)>,
    /// Why the preview's sound could not start, for the Media sheet.
    pub(crate) presentation_sound_error: Option<String>,
    /// Campaign icons decoded once, keyed by their file path and the file's
    /// modification time. A replaced icon is decoded again; a file that will
    /// not decode is `None`, so the fallback is not retried every frame.
    pub(crate) campaign_icons:
        HashMap<std::path::PathBuf, (Option<std::time::SystemTime>, Option<Arc<RenderImage>>)>,
    /// Campaign preset SVGs read once, keyed by their file path and the
    /// file's modification time. The bytes are the vendored Tabler file;
    /// the dialog and the rail tint them with `currentColor`.
    pub(crate) campaign_svgs: HashMap<std::path::PathBuf, CampaignSvg>,
    /// The new-campaign form's name field.
    pub(crate) home_campaign_name_input: Entity<InputState>,
    /// The typed campaign name in the delete-campaign confirmation.
    pub(crate) home_confirm_input: Entity<InputState>,
    /// The new name in the rename form.
    pub(crate) home_rename_input: Entity<InputState>,
    /// The new name in a character's or a note's rename form.
    pub(crate) home_item_rename_input: Entity<InputState>,
    /// The system dialog's typed fallback, shown only when it cannot open.
    pub(crate) home_path_input: Entity<InputState>,
    /// The new-category name on the start screen.
    pub(crate) home_category_input: Entity<InputState>,
    /// Whether the new-category field was showing on the last frame, so it is
    /// focused and cleared once per opening.
    pub(crate) home_category_shown: bool,
    /// The library panel's new-category name.
    pub(crate) library_category_input: Entity<InputState>,
    /// The library panel's map rename field.
    pub(crate) library_rename_input: Entity<InputState>,
    /// The Notes tab's new-folder name and the internal path picker.
    pub(crate) note_folder_input: Entity<InputState>,
    pub(crate) note_move_input: Entity<InputState>,
    /// Whether each note field was showing on the last frame, so it is
    /// focused and cleared once per opening.
    pub(crate) note_folder_shown: bool,
    /// The Media tab's and panel's two fields.
    pub(crate) media_folder_input: Entity<InputState>,
    pub(crate) media_move_input: Entity<InputState>,
    /// The presentation's free angle, beside the four quarter turns.
    pub(crate) media_rotation_input: Entity<InputState>,
    /// The presentation revision the angle field was last filled for, so a
    /// chip press refills it and typing is not overwritten.
    pub(crate) media_rotation_shown: Option<u64>,
    /// Whether each Media field was showing on the last frame.
    pub(crate) media_folder_shown: bool,
    pub(crate) media_move_shown: bool,
    pub(crate) note_move_shown: bool,
    /// Which start-screen modal was up on the last frame, so focus follows
    /// the form, the dialog fallback and the screen itself instead of being taken on
    /// every frame.
    pub(crate) home_modal_shown: Option<HomeModalShown>,
    /// The start screen's content scroll: the map cards, or a character or
    /// note list, so an arrow that leaves the visible part brings the row it
    /// landed on into view instead of moving an unseen highlight.
    pub(crate) home_scroll: ScrollHandle,
    /// The start screen's campaign list scroll, for the same reason.
    pub(crate) home_campaign_scroll: ScrollHandle,
    /// The campaign row the pointer is over, if any.
    ///
    /// Hover is a drawing state of its own: the pointer marks the row it is
    /// over without moving the selection, so a DM can see the difference
    /// between "this is the campaign the rail points at" and "the pointer is
    /// on this one".
    pub(crate) campaign_hover: Option<usize>,
    /// The no-campaign pane's scroll, when the recent sections make it taller
    /// than the window.
    pub(crate) home_welcome_scroll: ScrollHandle,
    /// The right-hand sheet's scroll position, so the proof can show the
    /// part of a long panel that is below the first screen.
    pub(crate) panel_scroll: ScrollHandle,
    /// The Notes panel's map-notes list and its whole notes tree. Each is a
    /// scroll region of its own: the top one stays small so the tree keeps
    /// the room it needs.
    pub(crate) notes_map_scroll: ScrollHandle,
    pub(crate) notes_tree_scroll: ScrollHandle,
    /// Whether the theme dropdown is open. The button and the list share it;
    /// it starts closed unless the proof hook asks for the open state.
    pub(crate) theme_menu_open: std::rc::Rc<std::cell::Cell<bool>>,
    /// Whether the language dropdown is open, on the same terms.
    pub(crate) language_menu_open: std::rc::Rc<std::cell::Cell<bool>>,
    /// The full-window settings screen's scroll position.
    pub(crate) settings_scroll: ScrollHandle,
    /// Whether the settings screen was up on the last frame, so its inputs
    /// are filled once per opening instead of once per frame.
    pub(crate) settings_visible: bool,
    /// Whether the document Settings sheet was up on the last frame.
    pub(crate) settings_panel_visible: bool,
    /// The character document screen's scroll position.
    pub(crate) character_scroll: ScrollHandle,
    /// Whether the character screen was up on the last frame.
    pub(crate) character_visible: bool,
    /// The one inline field editor the character screen uses: clicking a
    /// value points it at that field, and the field draws it in place.
    pub(crate) character_field_input: Entity<InputState>,
    /// Which field the inline editor is editing.
    pub(crate) character_field_target: Option<CharacterTarget>,
    /// The amount the Combat section's damage, heal and short-rest controls
    /// use.
    pub(crate) character_amount_input: Entity<InputState>,
    /// The character's free-form notes, which are multi-line.
    /// The note reader and editor, shared with a real OS window.
    pub(crate) note_surface: Option<Entity<super::home::note_surface::NoteSurface>>,
    /// The note the surface was created for.
    pub(crate) note_surface_note: Option<uuid::Uuid>,
    /// The autosave generation: a newer edit cancels the older timer.
    pub(crate) note_generation: u64,
    /// A failed write stops the automatic retry until an explicit action.
    pub(crate) note_autosave_stopped: bool,
    /// Whether the floating note window fills the app window.
    pub(crate) note_maximized: bool,
    /// The typed amount the Combat section's damage, heal and rest controls
    /// use. It is editor state, not saved in the character file.
    pub(crate) character_amount: String,
    /// The map epoch the renderer's caches belong to.
    ///
    /// A map change is a new texture. The renderer caches uploads by asset
    /// name, and the old map's texture would stay for the rest of the run, so
    /// the renderer is rebuilt when the model's epoch moves.
    pub(crate) map_epoch: u64,

    pub(crate) label_input: Entity<InputState>,
    /// The Characters panel's search field.
    pub(crate) character_search_input: Entity<InputState>,
    /// The selected token's free size, in grid cells.
    pub(crate) token_cells_input: Entity<InputState>,
    /// The selected token's rotation, in degrees.
    pub(crate) token_rotation_input: Entity<InputState>,
    /// The selected token's body and label colours.
    pub(crate) token_color_picker: Entity<ColorPickerState>,
    pub(crate) token_label_color_picker: Entity<ColorPickerState>,
    /// The custom accent colour in Settings.
    pub(crate) accent_picker: Entity<ColorPickerState>,
    /// The ping ring's stroke colour in document Settings.
    pub(crate) ping_color_picker: Entity<ColorPickerState>,
    /// The language the inputs' placeholders were last written in.
    pub(crate) last_language: pw_i18n::Language,
    pub(crate) grid_input: Entity<InputState>,
    pub(crate) token_size_input: Entity<InputState>,
    /// The ping ring's stroke width in document Settings.
    pub(crate) ping_thickness_input: Entity<InputState>,
    /// Which token the property fields were last filled from, so typing is
    /// not overwritten by a sync on the next frame.
    pub(crate) property_token: Option<uuid::Uuid>,
    /// Which panel the inputs were last filled from.
    pub(crate) synced_panel: Option<Panel>,
    pub(crate) _input_subs: Vec<Subscription>,
    pub(crate) _observed: Subscription,
}

/// The product mark for the window's chrome.
///
/// It is the light tile from `assets/icons/tile/`, compiled into the binary:
/// the logo is a black-outlined mark, so on the dark HUD it needs its own
/// light ground. Decoding happens once per window, not once per frame.
pub(crate) fn brand_image() -> Option<Arc<RenderImage>> {
    let bytes = include_bytes!("../../../../assets/icons/tile/planeweaver-light-256.png");
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

/// Decode an image file into the BGRA image GPUI's atlas expects.
///
/// The icon and preview caches both go through this; a file that will not
/// decode is `None`, never an error that stops the frame.
pub(crate) fn decode_image_file(path: &std::path::Path) -> Option<Arc<RenderImage>> {
    let image = image::open(path).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

impl DmView {
    /// Focus the Media panel's open field once per opening, and give the
    /// keyboard back when it closes. A field opened by a press is not stolen
    /// again on the next frame.
    pub(crate) fn sync_media_field_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (folder_open, move_open, folder_draft, move_draft) = {
            let app = &self.model.read(cx).app;
            (
                app.media.new_folder.is_some(),
                app.media.moving.is_some(),
                app.media.new_folder.clone().unwrap_or_default(),
                app.media
                    .moving
                    .as_ref()
                    .map(|moving| moving.folder.clone())
                    .unwrap_or_default(),
            )
        };
        if folder_open && !self.media_folder_shown {
            self.media_folder_shown = true;
            self.media_folder_input
                .update(cx, |state, cx| state.set_value(folder_draft, window, cx));
            let handle = self
                .media_folder_input
                .read(cx)
                .presentation()
                .focus_handle()
                .clone();
            window.focus(&handle, cx);
        } else if !folder_open && self.media_folder_shown {
            self.media_folder_shown = false;
            if !move_open {
                window.focus(&self.focus, cx);
            }
        }
        if move_open && !self.media_move_shown {
            self.media_move_shown = true;
            self.media_move_input
                .update(cx, |state, cx| state.set_value(move_draft, window, cx));
            let handle = self
                .media_move_input
                .read(cx)
                .presentation()
                .focus_handle()
                .clone();
            window.focus(&handle, cx);
        } else if !move_open && self.media_move_shown {
            self.media_move_shown = false;
            if !folder_open {
                window.focus(&self.focus, cx);
            }
        }
    }

    /// The mark at a given logical size, or an empty box if the PNG ever
    /// fails to decode (the tab still lays out).
    pub(crate) fn brand_mark(&self, size: f32) -> AnyElement {
        match &self.brand {
            Some(image) => img(ImageSource::Render(Arc::clone(image)))
                .object_fit(ObjectFit::Contain)
                .w(px(size))
                .h(px(size))
                .flex_shrink_0()
                .into_any_element(),
            None => div().w(px(size)).h(px(size)).into_any_element(),
        }
    }

    pub(crate) fn new(
        model: Entity<Model>,
        device: wgpu::Device,
        queue: wgpu::Queue,
        shared: std::sync::Arc<SharedTextures>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let label_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("tokens.label.placeholder"))
        });
        let token_cells_input = cx.new(|cx| InputState::new(window, cx));
        let token_rotation_input = cx.new(|cx| InputState::new(window, cx));
        let token_color_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(hsla_from_token_color(TokenColor::RED))
        });
        let token_label_color_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx)
                .default_value(hsla_from_token_color(TokenColor::LIGHT))
        });
        let initial_accent = {
            let model = model.read(cx);
            effective_accent(cx.theme(), model.app.appearance.accent).0
        };
        let accent_picker =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(initial_accent));
        let initial_ping = model
            .read(cx)
            .app
            .document
            .ping
            .color
            .map(hsla_from_token_color)
            .unwrap_or_else(|| cx.theme().primary);
        let ping_color_picker =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(initial_ping));
        let grid_input = cx.new(|cx| InputState::new(window, cx));
        let token_size_input = cx.new(|cx| InputState::new(window, cx));
        let ping_thickness_input = cx.new(|cx| InputState::new(window, cx));
        let home_campaign_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("home.form.name.placeholder"))
        });
        let home_confirm_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("home.confirm.name.placeholder"))
        });
        let home_rename_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("home.form.name.placeholder"))
        });
        let home_item_rename_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(pw_i18n::t("modal.name")));
        let home_path_input = cx
            .new(|cx| InputState::new(window, cx).placeholder(pw_i18n::t("home.path.placeholder")));
        let home_category_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("home.categories.new.placeholder"))
        });
        let library_category_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("home.categories.new.placeholder"))
        });
        let library_rename_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(pw_i18n::t("modal.name")));
        let note_folder_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("home.note.folder.name_placeholder"))
        });
        let note_move_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("home.note.folder.path_placeholder"))
        });
        let media_folder_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(pw_i18n::t("home.media.folder.name_placeholder"))
        });
        let media_move_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(pw_i18n::t("home.media.folder.path_placeholder"))
        });
        let media_rotation_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("media.present.rotate.placeholder"))
        });
        let character_field_input = cx.new(|cx| InputState::new(window, cx));
        let character_amount_input = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
        let character_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(pw_i18n::t("characters.search.placeholder"))
        });
        let mut subs = Vec::new();
        let search_model = model.clone();
        subs.push(cx.subscribe(
            &character_search_input,
            move |_this, state, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    let text = state.read(cx).value().to_string();
                    search_model.update(cx, |model, cx| {
                        model.app.set_character_search(&text);
                        cx.notify();
                    });
                }
            },
        ));
        let form_name_model = model.clone();
        subs.push(cx.subscribe(
            &home_campaign_name_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    form_name_model.update(cx, |model, cx| {
                        model.app.home_form_set_name(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    form_name_model.update(cx, |model, cx| {
                        let _ = model.app.home_form_create();
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let confirm_model = model.clone();
        subs.push(cx.subscribe(
            &home_confirm_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    confirm_model.update(cx, |model, cx| {
                        model.app.home_set_confirm_typed(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    confirm_model.update(cx, |model, cx| {
                        let _ = model.app.home_confirm_delete();
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let rename_model = model.clone();
        subs.push(cx.subscribe(
            &home_rename_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    rename_model.update(cx, |model, cx| {
                        model.app.home_set_rename_name(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    rename_model.update(cx, |model, cx| {
                        let _ = model.app.home_submit_rename();
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let item_rename_model = model.clone();
        subs.push(cx.subscribe(
            &home_item_rename_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    item_rename_model.update(cx, |model, cx| {
                        model.app.home_set_item_rename_name(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    item_rename_model.update(cx, |model, cx| {
                        let _ = model.app.home_submit_item_rename();
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let library_rename_model = model.clone();
        subs.push(cx.subscribe(
            &library_rename_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    library_rename_model.update(cx, |model, cx| {
                        model.app.library_set_rename_name(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    library_rename_model.update(cx, |model, cx| {
                        let _ = model.app.library_submit_rename();
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let path_model = model.clone();
        subs.push(cx.subscribe(
            &home_path_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    path_model.update(cx, |model, cx| {
                        model.app.home_set_typed_path(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    path_model.update(cx, |model, cx| model.accept_typed_path(cx));
                }
                _ => {}
            },
        ));
        let category_model = model.clone();
        subs.push(cx.subscribe(
            &home_category_input,
            move |_this, state, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let name = state.read(cx).value().to_string();
                    category_model.update(cx, |model, cx| {
                        let _ = model.app.home_create_category(&name);
                        cx.notify();
                    });
                }
            },
        ));
        let input_model = model.clone();
        subs.push(
            cx.subscribe(&label_input, move |_this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                input_model.update(cx, |model, cx| {
                    if let Some(id) = model.app.token_selection.primary() {
                        if model.app.set_token_label(id, text) {
                            model.schedule_save_wake(cx);
                            cx.notify();
                        }
                    }
                });
            }),
        );

        let cells_model = model.clone();
        subs.push(cx.subscribe(
            &token_cells_input,
            move |_this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                let Ok(cells) = text.trim().parse::<f32>() else {
                    return;
                };
                // The panel offers a practical range; the model itself has
                // no upper bound. The same practical range the panel offers.
                let cells = cells.clamp(0.05, 20.0);
                cells_model.update(cx, |model, cx| {
                    if let Some(id) = model.app.token_selection.primary() {
                        if model
                            .app
                            .apply_token_edit(id, TokenEdit::Size(TokenSize::from_cells(cells)))
                        {
                            model.schedule_save_wake(cx);
                            cx.notify();
                        }
                    }
                });
            },
        ));

        let rotation_model = model.clone();
        subs.push(cx.subscribe(
            &token_rotation_input,
            move |_this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                let Ok(degrees) = text.trim().parse::<f32>() else {
                    return;
                };
                rotation_model.update(cx, |model, cx| {
                    if let Some(id) = model.app.token_selection.primary() {
                        if model.app.apply_token_edit(id, TokenEdit::Rotation(degrees)) {
                            model.schedule_save_wake(cx);
                            cx.notify();
                        }
                    }
                });
            },
        ));

        let color_model = model.clone();
        subs.push(cx.subscribe(
            &token_color_picker,
            move |_this, _state, event: &ColorPickerEvent, cx| {
                let ColorPickerEvent::Change(Some(color)) = event else {
                    return;
                };
                let color = token_color_from_hsla(*color);
                color_model.update(cx, |model, cx| {
                    if let Some(id) = model.app.token_selection.primary() {
                        if model.app.set_token_color(id, color) {
                            model.schedule_save_wake(cx);
                            cx.notify();
                        }
                    }
                });
            },
        ));

        let label_color_model = model.clone();
        subs.push(cx.subscribe(
            &token_label_color_picker,
            move |_this, _state, event: &ColorPickerEvent, cx| {
                let ColorPickerEvent::Change(Some(color)) = event else {
                    return;
                };
                let color = token_color_from_hsla(*color);
                label_color_model.update(cx, |model, cx| {
                    if let Some(id) = model.app.token_selection.primary() {
                        if model.app.set_token_label_color(id, color) {
                            model.schedule_save_wake(cx);
                            cx.notify();
                        }
                    }
                });
            },
        ));

        let accent_model = model.clone();
        subs.push(cx.subscribe(
            &accent_picker,
            move |_this, _state, event: &ColorPickerEvent, cx| {
                let ColorPickerEvent::Change(Some(color)) = event else {
                    return;
                };
                let rgba = Rgba::from(*color);
                let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                let accent = pw_app::appearance::AccentColor::new(
                    channel(rgba.r),
                    channel(rgba.g),
                    channel(rgba.b),
                );
                accent_model.update(cx, |model, _| {
                    model.app.set_accent(Some(accent));
                    let _ = model.app.save_appearance();
                });
                let appearance = accent_model.read(cx).app.appearance.clone();
                apply_appearance_to_theme(cx, &appearance);
            },
        ));

        let ping_model = model.clone();
        subs.push(cx.subscribe(
            &ping_color_picker,
            move |_this, _state, event: &ColorPickerEvent, cx| {
                let ColorPickerEvent::Change(Some(color)) = event else {
                    return;
                };
                let color = token_color_from_hsla(*color);
                ping_model.update(cx, |model, cx| {
                    model.app.settings_ping_color = Some(color);
                    cx.notify();
                });
            },
        ));

        let settings_subscriptions = [
            (grid_input.clone(), SettingsField::Grid),
            (token_size_input.clone(), SettingsField::TokenSize),
            (ping_thickness_input.clone(), SettingsField::PingThickness),
        ];
        for (input, field) in settings_subscriptions {
            let input_model = model.clone();
            subs.push(
                cx.subscribe(&input, move |_this, state, event: &InputEvent, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let text = state.read(cx).value().to_string();
                    input_model.update(cx, |model, _| model.set_settings_field(field, &text));
                }),
            );
        }

        let field_model = model.clone();
        subs.push(cx.subscribe(
            &character_field_input,
            move |this, state, event: &InputEvent, cx| {
                let Some(target) = this.character_field_target else {
                    return;
                };
                match event {
                    InputEvent::Change => {
                        let text = state.read(cx).value().to_string();
                        let result = field_model.update(cx, |model, _| {
                            model
                                .app
                                .home_mut()
                                .map(|home| home.apply_character_target(target, &text))
                        });
                        if let Some(Err(error)) = result {
                            field_model.update(cx, |model, _| {
                                if let Some(open) = model
                                    .app
                                    .home_mut()
                                    .and_then(crate::HomeState::character_mut)
                                {
                                    open.save = CharacterSave::Failed(error.clone());
                                }
                            });
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        field_model.update(cx, |model, cx| {
                            if let Some(home) = model.app.home_mut() {
                                home.save_character();
                            }
                            cx.notify();
                        });
                        this.character_field_target = None;
                        cx.notify();
                    }
                    _ => {}
                }
            },
        ));
        subs.push(cx.subscribe(
            &character_amount_input,
            move |this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                this.character_amount = state.read(cx).value().to_string();
                cx.notify();
            },
        ));
        let folder_model = model.clone();
        subs.push(cx.subscribe(
            &note_folder_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    folder_model.update(cx, |model, cx| {
                        // The sheet's one field is the new-folder draft or,
                        // while the rename form is in front, the name being
                        // edited. They never show together.
                        if model.app.notes_panel.rename.is_some() {
                            model.app.notes_panel_set_rename_name(&text);
                        } else {
                            model.app.home_set_note_folder_draft(&text);
                            model.app.notes_panel_set_folder_draft(&text);
                        }
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    folder_model.update(cx, |model, cx| {
                        if model.app.notes_panel.rename.is_some() {
                            let _ = model.app.notes_panel_submit_rename();
                        } else if model.app.notes_open {
                            let _ = model.app.notes_panel_create_folder();
                        } else {
                            let _ = model.app.home_create_note_folder();
                        }
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let move_model = model.clone();
        subs.push(cx.subscribe(
            &note_move_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    move_model.update(cx, |model, cx| {
                        model.app.home_set_note_move_draft(&text);
                        model.app.notes_panel_set_move_draft(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    move_model.update(cx, |model, cx| {
                        if model.app.notes_open {
                            let _ = model.app.notes_panel_submit_move();
                        } else {
                            let _ = model.app.home_submit_note_move();
                        }
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let folder_model = model.clone();
        subs.push(cx.subscribe(
            &media_folder_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    folder_model.update(cx, |model, cx| {
                        model.app.media_set_new_folder(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    folder_model.update(cx, |model, cx| {
                        let _ = model.app.media_commit_new_folder();
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let move_model = model.clone();
        subs.push(cx.subscribe(
            &media_move_input,
            move |_this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = state.read(cx).value().to_string();
                    move_model.update(cx, |model, cx| {
                        model.app.media_set_move_folder(&text);
                        cx.notify();
                    });
                }
                InputEvent::PressEnter { .. } => {
                    move_model.update(cx, |model, cx| {
                        let _ = model.app.media_commit_move();
                        cx.notify();
                    });
                }
                _ => {}
            },
        ));
        let rotation_model = model.clone();
        subs.push(cx.subscribe(
            &media_rotation_input,
            move |_this, state, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
                    return;
                }
                let text = state.read(cx).value().to_string();
                let Ok(degrees) = text.trim().trim_end_matches('°').trim().parse::<f32>() else {
                    return;
                };
                rotation_model.update(cx, |model, cx| {
                    if model.app.rotate_presentation(degrees) {
                        cx.notify();
                    }
                });
            },
        ));
        let observed = cx.observe(&model, |_, _, cx| cx.notify());
        let map_epoch = model.read(cx).map_epoch;
        let renderer = Renderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm)
            .expect("a renderer")
            .with_shared_textures(shared);
        // The present path needs its own pipeline (a pipeline is bound to its
        // target's format), so the cold start pays for one more shader module
        // and one more Vulkan pipeline. Timed, because cold start is measured.
        let present_started = Instant::now();
        let present = PresentPath::new(&renderer);
        if std::env::var_os("PLANEWEAVER_STARTUP_LOG").is_some() {
            eprintln!(
                "planeweaver: the present path's pipeline in {:.1} ms",
                present_started.elapsed().as_secs_f64() * 1000.0
            );
        }
        Self {
            model,
            focus: cx.focus_handle(),
            renderer,
            present,
            image: None,
            recent_images: VecDeque::new(),
            brand: brand_image(),
            fitted: false,
            last_size: None,
            fit_on_resize: std::env::var("PLANEWEAVER_GPUI_SIZE").is_ok(),
            proof_zoom: std::env::var("PLANEWEAVER_GPUI_ZOOM")
                .ok()
                .and_then(|value| value.parse::<f32>().ok())
                .filter(|zoom| *zoom > 0.0),
            thumbs: HashMap::new(),
            thumbs_panel: None,
            home_thumbs: HashMap::new(),
            media_thumbs: HashMap::new(),
            media_play: None,
            media_maximized: std::env::var("PLANEWEAVER_GPUI_MEDIA_MAXIMIZE").is_ok(),
            presentation: PresentationSurface::default(),
            presentation_animating: false,
            presentation_error: None,
            presentation_sound_error: None,
            campaign_icons: HashMap::new(),
            campaign_svgs: HashMap::new(),
            home_campaign_name_input,
            home_confirm_input,
            home_rename_input,
            home_item_rename_input,
            home_path_input,
            home_category_input,
            note_folder_input,
            note_move_input,
            media_folder_input,
            media_move_input,
            media_rotation_input,
            media_rotation_shown: None,
            note_folder_shown: false,
            media_folder_shown: false,
            media_move_shown: false,
            note_move_shown: false,
            home_category_shown: false,
            library_category_input,
            library_rename_input,
            home_modal_shown: None,
            home_scroll: ScrollHandle::new(),
            home_campaign_scroll: ScrollHandle::new(),
            campaign_hover: std::env::var("PLANEWEAVER_GPUI_HOME_HOVER")
                .ok()
                .and_then(|value| value.parse().ok()),
            home_welcome_scroll: ScrollHandle::new(),
            panel_scroll: ScrollHandle::new(),
            notes_map_scroll: ScrollHandle::new(),
            notes_tree_scroll: ScrollHandle::new(),
            theme_menu_open: std::rc::Rc::new(std::cell::Cell::new(
                std::env::var("PLANEWEAVER_GPUI_THEME_MENU").is_ok_and(|value| value != "0"),
            )),
            language_menu_open: std::rc::Rc::new(std::cell::Cell::new(
                std::env::var("PLANEWEAVER_GPUI_LANGUAGE_MENU").is_ok_and(|value| value != "0"),
            )),
            settings_scroll: ScrollHandle::new(),
            settings_visible: false,
            settings_panel_visible: false,
            character_scroll: ScrollHandle::new(),
            character_visible: false,
            character_field_input,
            character_field_target: None,
            character_amount_input,
            note_surface: None,
            note_surface_note: None,
            note_generation: 0,
            note_autosave_stopped: false,
            note_maximized: false,
            note_position: None,
            media_position: None,
            floating_drag: None,
            character_amount: String::new(),
            map_epoch,
            label_input,
            character_search_input,
            token_cells_input,
            token_rotation_input,
            token_color_picker,
            token_label_color_picker,
            accent_picker,
            ping_color_picker,
            last_language: pw_i18n::language(),
            grid_input,
            token_size_input,
            ping_thickness_input,
            property_token: None,
            synced_panel: None,
            _input_subs: subs,
            _observed: observed,
        }
    }

    /// Schedule the note's 400 ms autosave.
    ///
    /// Each edit increments the generation; a timer only saves when its
    /// generation is still the newest. A failed write sets
    /// `note_autosave_stopped`, so the loop does not spin against a read-only
    /// folder or a file changed on disk.
    pub(crate) fn schedule_note_save(&mut self, cx: &mut Context<Self>) {
        if self.note_autosave_stopped {
            return;
        }
        self.note_generation = self.note_generation.wrapping_add(1);
        let generation = self.note_generation;
        let model = self.model.clone();
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            let saved = model.update(cx, |model, cx| {
                if view.read_with(cx, |view, _| view.note_generation).ok() != Some(generation) {
                    return false;
                }
                let ok = model.app.home_save_note();
                cx.notify();
                ok
            });
            let _ = view.update(cx, |view, cx| {
                if !saved {
                    if let Some(open) = model.read(cx).app.home().and_then(HomeState::note) {
                        if matches!(
                            open.save,
                            NoteSave::ReadOnly
                                | NoteSave::ChangedOnDisk
                                | NoteSave::Deleted
                                | NoteSave::FolderGone
                        ) {
                            view.note_autosave_stopped = true;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Begin a drag of a floating card from its chrome.
    ///
    /// A maximized card fills the window, so there is nowhere to drag it:
    /// the gesture is ignored until it is restored.
    pub(crate) fn begin_floating_drag(
        &mut self,
        card: FloatingCard,
        pointer: (f32, f32),
        origin: (f32, f32),
    ) {
        if (card == FloatingCard::Note && self.note_maximized)
            || (card == FloatingCard::Media && self.media_maximized)
        {
            return;
        }
        self.floating_drag = Some(FloatingDrag {
            card,
            pointer,
            origin,
        });
    }

    /// Move the card being dragged to `pointer`, clamped to the window.
    pub(crate) fn drag_floating(
        &mut self,
        pointer: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.floating_drag else {
            return;
        };
        let (size, area) = match drag.card {
            FloatingCard::Note => {
                let viewport = window.viewport_size();
                let area = (viewport.width.as_f32(), viewport.height.as_f32());
                let (_, _, width, height) =
                    crate::gpui_shell::home::note_window_rect(area.0, area.1, false);
                ((width, height), area)
            }
            FloatingCard::Media => {
                let area = crate::gpui_shell::media_view::media_content_size(window);
                let (_, _, width, height) =
                    crate::gpui_shell::media_view::media_window_rect(area.0, area.1, false);
                ((width, height), area)
            }
        };
        let moved = drag.moved(pointer, size, area);
        match drag.card {
            FloatingCard::Note => self.note_position = Some(moved),
            FloatingCard::Media => self.media_position = Some(moved),
        }
        cx.notify();
    }

    /// End a floating-card drag at the release.
    pub(crate) fn end_floating_drag(&mut self, cx: &mut Context<Self>) {
        if self.floating_drag.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn text_inputs(&self, cx: &App) -> Vec<Entity<InputState>> {
        let mut inputs = vec![
            self.label_input.clone(),
            self.token_cells_input.clone(),
            self.token_rotation_input.clone(),
            self.grid_input.clone(),
            self.token_size_input.clone(),
            self.home_campaign_name_input.clone(),
            self.home_confirm_input.clone(),
            self.home_rename_input.clone(),
            self.home_item_rename_input.clone(),
            self.home_path_input.clone(),
            self.home_category_input.clone(),
            self.note_folder_input.clone(),
            self.note_move_input.clone(),
            self.library_category_input.clone(),
            self.library_rename_input.clone(),
            self.character_field_input.clone(),
            self.character_amount_input.clone(),
            self.character_search_input.clone(),
        ];
        // The colour pickers own a hex field of their own. Without it here,
        // typing a colour would switch tools on every hex digit: `3` is a
        // valid hex digit and the Token tool's key.
        for picker in [
            &self.token_color_picker,
            &self.token_label_color_picker,
            &self.accent_picker,
            &self.ping_color_picker,
        ] {
            inputs.push(picker.read(cx).hex_input().clone());
        }
        inputs
    }

    pub(crate) fn sync_inputs(
        &mut self,
        panel: Option<Panel>,
        refresh: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.last_language != pw_i18n::language() {
            self.last_language = pw_i18n::language();
            self.refresh_placeholders(window, cx);
        }
        if refresh && panel != Some(Panel::Settings) {
            // A new sheet starts at the top; the previous sheet's position
            // must not carry into it.
            self.panel_scroll
                .set_offset(gpui_kit::point(px(0.0), px(0.0)));
        }
        if panel == Some(Panel::Settings) && refresh {
            let values = {
                let model = self.model.read(cx);
                let app = &model.app;
                (
                    app.settings_grid_size.to_string(),
                    cells_text(TokenSize::from_pixels(
                        app.settings_token_size,
                        &app.document.grid,
                    )),
                    format!("{:.1}", app.settings_ping_thickness),
                )
            };
            self.set_input_value(&self.grid_input.clone(), &values.0, window, cx);
            self.set_input_value(&self.token_size_input.clone(), &values.1, window, cx);
            self.set_input_value(&self.ping_thickness_input.clone(), &values.2, window, cx);
            let ping = {
                let model = self.model.read(cx);
                model
                    .app
                    .settings_ping_color
                    .map(hsla_from_token_color)
                    .unwrap_or_else(|| cx.theme().primary)
            };
            let picker = self.ping_color_picker.clone();
            picker.update(cx, |state, cx| state.set_value(ping, window, cx));
            // Proof hook: a screenshot of a field being edited. It puts the
            // text in and focuses the field, once, as the panel opens. Off
            // unless asked for, like the other hooks.
            if let Ok(spec) = std::env::var("PLANEWEAVER_GPUI_SETTINGS_EDIT") {
                let (field, text) = spec.split_once(':').unwrap_or(("grid", ""));
                let input = match field {
                    "token" => self.token_size_input.clone(),
                    _ => self.grid_input.clone(),
                };
                self.set_input_value(&input, text, window, cx);
                let handle = input.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }
        }
        if panel == Some(Panel::Settings) {
            // The accent is the theme's own unless a colour was picked, so a
            // theme change moves it. The picker and its hex must show the
            // colour the deck is actually wearing; `set_value` emits no
            // change (the picker did not cause it) and the comparison keeps
            // this from asking for a frame every frame. An open picker is
            // left alone so a slider under the pointer is not rewritten
            // mid-drag.
            let effective = {
                let model = self.model.read(cx);
                effective_accent(cx.theme(), model.app.appearance.accent).0
            };
            let picker = self.accent_picker.clone();
            let needs_sync = {
                let state = picker.read(cx);
                !state.is_open() && state.value() != Some(effective)
            };
            if needs_sync {
                picker.update(cx, |state, cx| state.set_value(effective, window, cx));
            }
        }
        // Proof hook: a screenshot of a long panel can start below the first
        // screen. Off unless asked for, like the other hooks.
        // `PLANEWEAVER_GPUI_SETTINGS_SCROLL` is the older name for the same
        // hook on Settings. The offset is re-applied for a moment because the
        // scroll area clamps it to the travel it knows before its body has
        // been laid out; one application would stop at whatever the first
        // frame measured.
        if refresh && panel.is_some() {
            let wanted = std::env::var("PLANEWEAVER_GPUI_PANEL_SCROLL")
                .or_else(|_| std::env::var("PLANEWEAVER_GPUI_SETTINGS_SCROLL"))
                .ok()
                .and_then(|value| value.parse::<f32>().ok());
            if let Some(offset) = wanted {
                let scroll = self.panel_scroll.clone();
                scroll.set_offset(gpui_kit::point(px(0.0), px(-offset)));
                cx.spawn(async move |view, cx| {
                    for _ in 0..40 {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(80))
                            .await;
                        scroll.set_offset(gpui_kit::point(px(0.0), px(-offset)));
                        if view.update(cx, |_, cx| cx.notify()).is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
        }
        if panel == Some(Panel::Tokens) {
            let selected = self
                .model
                .read(cx)
                .app
                .token_selection
                .primary()
                .and_then(|id| {
                    let app = &self.model.read(cx).app;
                    app.document
                        .tokens
                        .iter()
                        .find(|token| token.id == id)
                        .map(|token| {
                            (
                                token.id,
                                token.label.clone(),
                                token.size,
                                token.rotation,
                                token.color,
                                token.label_color,
                            )
                        })
                });
            let should_sync =
                matches!(&selected, Some((id, ..)) if self.property_token != Some(*id));
            if should_sync {
                if let Some((id, label, size, rotation, color, label_color)) = selected {
                    self.property_token = Some(id);
                    self.set_input_value(&self.label_input.clone(), &label, window, cx);
                    self.set_input_value(
                        &self.token_cells_input.clone(),
                        &cells_text(size),
                        window,
                        cx,
                    );
                    self.set_input_value(
                        &self.token_rotation_input.clone(),
                        &format!("{rotation:.0}"),
                        window,
                        cx,
                    );
                    let color_picker = self.token_color_picker.clone();
                    color_picker.update(cx, |state, cx| {
                        state.set_value(hsla_from_token_color(color), window, cx);
                    });
                    let label_picker = self.token_label_color_picker.clone();
                    label_picker.update(cx, |state, cx| {
                        state.set_value(hsla_from_token_color(label_color), window, cx);
                    });
                }
            }
        }
        if panel != Some(Panel::Tokens) && self.property_token.is_some() {
            // Dropping the panel makes the pickers forget the token, so
            // reopening it fills them from the selection.
            self.property_token = None;
        }
        // The presentation's angle field follows the picture, not the other
        // way round: a quarter-turn chip, a reset or a new item refills it,
        // and typing into it is what moves the picture.
        if panel == Some(Panel::Media) {
            let shown = {
                let app = &self.model.read(cx).app;
                app.presenting().map(|presentation| {
                    (app.presentation_revision(), presentation.rotation_degrees())
                })
            };
            let should_sync = match &shown {
                Some((revision, _)) => self.media_rotation_shown != Some(*revision),
                None => true,
            };
            if let Some((revision, angle)) = shown {
                if should_sync {
                    self.set_input_value(
                        &self.media_rotation_input.clone(),
                        &angle_text(angle),
                        window,
                        cx,
                    );
                }
                self.media_rotation_shown = Some(revision);
            } else {
                self.media_rotation_shown = None;
            }
        } else {
            self.media_rotation_shown = None;
        }
    }

    /// Focus the Notes panel's open field once per opening, and give the
    /// keyboard back when it closes. The tab's own fields are handled by the
    /// start screen; this is the sheet's copy of the same rule.
    pub(crate) fn sync_notes_panel_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (open, folder_open, move_open, folder_draft, moving) = {
            let app = &self.model.read(cx).app;
            (
                app.notes_open,
                app.notes_panel.new_folder.is_some(),
                app.notes_panel.moving.is_some(),
                app.notes_panel.new_folder.clone().unwrap_or_default(),
                app.notes_panel.moving.clone(),
            )
        };
        if !open {
            if self.note_folder_shown || self.note_move_shown {
                self.note_folder_shown = false;
                self.note_move_shown = false;
                window.focus(&self.focus, cx);
            }
            return;
        }
        if folder_open && !self.note_folder_shown {
            self.note_folder_shown = true;
            self.note_folder_input
                .update(cx, |state, cx| state.set_value(folder_draft, window, cx));
            let handle = self
                .note_folder_input
                .read(cx)
                .presentation()
                .focus_handle()
                .clone();
            window.focus(&handle, cx);
        } else if !folder_open && self.note_folder_shown {
            self.note_folder_shown = false;
            if !move_open {
                window.focus(&self.focus, cx);
            }
        }
        if let Some(moving) = moving {
            if !self.note_move_shown {
                self.note_move_shown = true;
                let draft = moving.draft.clone();
                self.note_move_input.update(cx, |state, cx| {
                    state.set_value(draft, window, cx);
                });
                let handle = self
                    .note_move_input
                    .read(cx)
                    .presentation()
                    .focus_handle()
                    .clone();
                window.focus(&handle, cx);
            }
        } else if self.note_move_shown {
            self.note_move_shown = false;
            if !folder_open {
                window.focus(&self.focus, cx);
            }
        }
    }

    /// Re-translate the placeholders the inputs were built with.
    ///
    /// An input owns its placeholder string, so a language change would
    /// otherwise leave the old language in every empty field until the window
    /// was rebuilt. The rest of the chrome redraws from the catalogue.
    pub(crate) fn refresh_placeholders(&self, window: &mut Window, cx: &mut Context<Self>) {
        for (input, key) in [
            (&self.label_input, "tokens.label.placeholder"),
            (&self.home_campaign_name_input, "home.form.name.placeholder"),
            (&self.home_confirm_input, "home.confirm.name.placeholder"),
            (&self.home_item_rename_input, "modal.name"),
            (&self.home_path_input, "home.path.placeholder"),
            (&self.home_category_input, "home.categories.new.placeholder"),
            (
                &self.library_category_input,
                "home.categories.new.placeholder",
            ),
            (&self.library_rename_input, "modal.name"),
            (&self.note_folder_input, "home.note.folder.name_placeholder"),
            (&self.note_move_input, "home.note.folder.path_placeholder"),
            (
                &self.character_search_input,
                "characters.search.placeholder",
            ),
        ] {
            input.update(cx, |state, cx| {
                state.set_placeholder(pw_i18n::t(key), window, cx)
            });
        }
    }

    pub(crate) fn set_input_value(
        &self,
        input: &Entity<InputState>,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if input.read(cx).value().as_ref() == value {
            return;
        }
        input.update(cx, |state, cx| state.set_value(value, window, cx));
    }

    /// One campaign's mark: the chosen image decoded, or the preset SVG's
    /// bytes, so a row can draw either without knowing which file it is.
    pub(crate) fn campaign_mark(
        &mut self,
        path: &std::path::Path,
        cx: &App,
    ) -> Option<CampaignMark> {
        let is_svg = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"));
        if !is_svg {
            return self.campaign_icon(path, cx).map(CampaignMark::Image);
        }
        let modified = std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok();
        if let Some((cached_modified, cached)) = self.campaign_svgs.get(path) {
            if *cached_modified == modified {
                return cached.clone().map(CampaignMark::Svg);
            }
        }
        let bytes: Option<Arc<[u8]>> = std::fs::read(path).ok().map(Arc::from);
        self.campaign_svgs
            .insert(path.to_path_buf(), (modified, bytes.clone()));
        bytes.map(CampaignMark::Svg)
    }

    /// One campaign's icon, decoded once per file version.
    pub(crate) fn campaign_icon(
        &mut self,
        path: &std::path::Path,
        _cx: &App,
    ) -> Option<Arc<RenderImage>> {
        let modified = std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok();
        if let Some((cached_modified, cached)) = self.campaign_icons.get(path) {
            if *cached_modified == modified {
                return cached.clone();
            }
        }
        let image = decode_image_file(path);
        self.campaign_icons
            .insert(path.to_path_buf(), (modified, image.clone()));
        image
    }

    pub(crate) fn thumb(&mut self, name: &str, cx: &App) -> Option<Arc<RenderImage>> {
        if let Some(image) = self.thumbs.get(name) {
            return Some(image.clone());
        }
        let (width, height, mut bgra) = {
            let model = self.model.read(cx);
            let directory = model.app.map_directory.as_ref()?;
            let path = directory.join("tokens").join(name);
            let image = image::open(&path).ok()?.thumbnail(96, 96).to_rgba8();
            let (width, height) = image.dimensions();
            (width, height, image.into_raw())
        };
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bgra)
            .expect("one pixel per texel");
        let render = Arc::new(RenderImage::new(vec![Frame::new(buffer)]));
        self.thumbs.insert(name.to_string(), Arc::clone(&render));
        Some(render)
    }

    /// Render the document to a BGRA image for GPUI.
    ///
    /// The map is built and drawn by the product's own crates; this only
    /// performs the bridge the spike measured.
    pub(crate) fn frame(
        &mut self,
        model: &Model,
        width: u32,
        height: u32,
        accent: TokenColor,
        window: &mut Window,
    ) -> Option<FrameTiming> {
        let started = Instant::now();
        let preview = model.app.player_view;
        // The DM's own preview draws what the players' window draws. When
        // something is being presented that is the presentation, not the
        // map, so turning it shows the same angle in both windows.
        if preview {
            if let Some(presentation) = model.app.presented_frame().cloned() {
                let revision = model.app.presentation_revision();
                let muted = model.app.presentation_muted();
                let volume = model.app.presentation_volume();
                // The players' window owns the sound when it exists; the
                // preview owns it only when it is the only presenting
                // surface, because both are on this one machine.
                let with_audio = !model.app.player_window;
                let drawn = self.presentation.draw(
                    &presentation,
                    revision,
                    (width, height),
                    Sound {
                        muted,
                        volume,
                        with_audio,
                    },
                    window,
                );
                self.presentation_animating = false;
                let image = match drawn {
                    Drawn::Image { image, animated } => {
                        self.presentation_animating = animated;
                        Some(image)
                    }
                    Drawn::Waiting { running } => {
                        self.presentation_animating = running;
                        None
                    }
                    Drawn::Failed(reason) => {
                        self.presentation.release(window);
                        self.presentation_error = Some((presentation.name.clone(), reason));
                        None
                    }
                };
                self.presentation_sound_error = self.presentation.take_sound_error();
                return Some(FrameTiming {
                    image: image.unwrap_or_else(|| black_frame(width, height)),
                    build: started.elapsed(),
                    readback: Duration::ZERO,
                    swizzle: Duration::ZERO,
                    total: started.elapsed(),
                    cost: FrameCost::default(),
                });
            }
            self.presentation.release(window);
            self.presentation_animating = false;
        }
        let (projection, source) = if preview {
            let camera = model.app.player_camera(width as f32, height as f32);
            (
                crate::player_projection(&camera, width as f32, height as f32, model.scale),
                &model.app.player_document,
            )
        } else {
            (
                view_projection(&model.app.camera, width, height, model.scale),
                &model.app.document,
            )
        };
        // A ping is transient view state shown to both audiences; a shared
        // measurement is shown only in the players' picture. The DM's own
        // ruler is chrome, so drawing it here too would double it.
        let pings = model.app.pings(Instant::now());
        let measure = if preview {
            model.app.shared_measurement()
        } else {
            None
        };
        let viewer = Viewer::new(ViewOptions {
            player_view: preview,
            selected_token: if preview {
                None
            } else {
                model.app.token_selection.primary()
            },
            ..Default::default()
        })
        .with_selected_tokens(if preview {
            Vec::new()
        } else {
            model.app.token_selection.ids().to_vec()
        })
        .with_pings(pings)
        .with_ping_style(
            pw_viewer::Rgba::from(model.app.ping_color(accent)),
            model.app.ping_thickness(),
        )
        .with_measure(measure);
        let list = viewer.build(source, &projection);
        let built = started.elapsed();

        let mut assets = model.app.assets();
        let (bgra, cost) =
            match self
                .present
                .pixels(&mut self.renderer, &list, width, height, &mut assets)
            {
                Ok(frame) => frame,
                Err(error) => {
                    eprintln!("planeweaver: the GPUI frame: {error}");
                    return None;
                }
            };
        let readback = cost.render + cost.wait;
        let swizzle = cost.copy;

        let buffer = ImageBuffer::<ImageRgba<u8>, Vec<u8>>::from_raw(width, height, bgra)
            .expect("one pixel per texel");
        let image = Arc::new(RenderImage::new(vec![Frame::new(buffer)]));
        Some(FrameTiming {
            image,
            build: built,
            readback,
            swizzle,
            total: started.elapsed(),
            cost,
        })
    }
}

pub(crate) struct FrameTiming {
    pub(crate) image: Arc<RenderImage>,
    pub(crate) build: Duration,
    pub(crate) readback: Duration,
    pub(crate) swizzle: Duration,
    pub(crate) total: Duration,
    /// The split the readback path measures for itself.
    pub(crate) cost: FrameCost,
}

#[cfg(test)]
mod brand_tests {
    #[::core::prelude::v1::test]
    fn the_embedded_mark_decodes() {
        let image = super::brand_image().expect("the embedded mark decodes");
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (256, 256));
    }
}
