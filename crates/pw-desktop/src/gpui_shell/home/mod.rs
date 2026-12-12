//! The start screen: the campaigns, the open one's maps, characters and
//! notes, and the actions.
//!
//! A campaign is a project. The library finds every campaign under its
//! roots, but only one is open in a window: the list on the left chooses it,
//! and the open campaign's maps, characters and notes are what the screen
//! shows. A map can also be opened on its own, outside any campaign, and an
//! image can be copied into a campaign (or into a new one named after its
//! folder) without ever moving or overwriting the original.
//!
//! This is the same window and the same [`Model`]; only what it draws and
//! which input it accepts change. [`DmView::home_screen`] is the frame, and
//! the [`Model`] methods are the actions the buttons and the keyboard call.
//! The new-campaign form is an overlay drawn from
//! [`DmView::home_modal_layer`] in the `modal` submodule. Choosing a path is
//! the operating system's file dialog, run off the UI thread; its typed
//! fallback is the only field the overlay adds.
//!
//! The previews are the campaign library's own 320 px cache
//! (`pw_store::library::CampaignLibrary::thumbnail`), decoded once per map and
//! held here. Nothing in this file scans a campaign directory, writes a map
//! session or opens a players' window; those rules are the library's and
//! `App`'s.

use super::*;
use crate::PathTarget;
use std::path::PathBuf;

pub(crate) mod file_surface;
pub(crate) mod media;
pub(crate) mod modal;
mod note;
mod note_highlight;
pub(crate) mod note_surface;
pub(crate) mod note_tree;
pub(crate) mod panes;

pub(crate) use note::note_window_rect;

/// A plain-text tooltip for a line whose own words can be truncated.
///
/// A row's second line and a path in the sidebar's foot are the row's only
/// places: a clipped "Carpeta de mapas · 2 mapas" loses the count, and a
/// clipped search root loses the folder. The tooltip repeats the whole line,
/// so truncation stays a layout decision and never loses what the person
/// needs to read.
pub(crate) fn text_tooltip(
    text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    struct TooltipText(SharedString);

    impl Render for TooltipText {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .max_w(px(360.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(cx.theme().popover)
                .border_1()
                .border_color(cx.theme().border)
                .shadow_md()
                .text_size(px(11.0))
                .text_color(cx.theme().foreground)
                .child(self.0.clone())
        }
    }

    let text = text.into();
    move |_window, cx| cx.new(|_| TooltipText(text.clone())).into()
}

/// A folder path with the home directory written as `~`.
pub(crate) fn folder_label(path: &std::path::Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if let Ok(rest) = path.strip_prefix(&home) {
            if rest.as_os_str().is_empty() {
                return "~".to_string();
            }
            return format!("~/{}", rest.display());
        }
    }
    path.display().to_string()
}

impl Model {
    /// The start screen's keyboard, including the modal in front.    ///
    /// The application's own [`crate::App::handle_home_key`] decides what a
    /// key means; this only keeps a field that has the keyboard from also
    /// quitting, and returns a quit asked for by the screen. A modal owns
    /// the arrows and Enter, and Escape closes it instead of quitting.
    pub(crate) fn home_key(&mut self, key: &str, typing: bool, cx: &mut Context<Self>) {
        if self.ignore_input {
            return;
        }
        if self.app.home_modal_open() {
            if !typing || key == "escape" {
                if let Some(code) = key_code(key) {
                    let _ = self.app.handle_key(code);
                }
                cx.notify();
            }
            return;
        }
        // The Notes list is a keyboard group of its own: the arrows move its
        // highlight and Enter opens the highlighted note.
        if self
            .app
            .home()
            .is_some_and(|home| home.section() == HomeSection::Notes && !home.is_note_open())
        {
            match key {
                "up" => {
                    if let Some(home) = self.app.home_mut() {
                        home.move_note_selection(-1);
                    }
                    cx.notify();
                    return;
                }
                "down" => {
                    if let Some(home) = self.app.home_mut() {
                        home.move_note_selection(1);
                    }
                    cx.notify();
                    return;
                }
                "enter" => {
                    if let Some(home) = self.app.home_mut() {
                        let _ = home.open_selected_note();
                    }
                    cx.notify();
                    return;
                }
                "left" => {
                    self.app.home_collapse_note_selection();
                    cx.notify();
                    return;
                }
                "right" => {
                    self.app.home_expand_note_selection();
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }
        // Enter opens the highlighted card. The shell routes it through the
        // background loader; the application's own key model would open it
        // on this thread.
        if key == "enter" {
            self.home_open(cx);
            return;
        }
        if !typing || key == "escape" {
            if let Some(code) = key_code(key) {
                if self.app.handle_key(code) {
                    cx.quit();
                    return;
                }
            }
            cx.notify();
        }
    }

    /// Open the highlighted map and, with it, the editor.
    ///
    /// The load itself runs on the background executor; the start screen
    /// stays up with a loading card until the finished map is installed.
    pub(crate) fn home_open(&mut self, cx: &mut Context<Self>) {
        let path = self
            .app
            .home()
            .and_then(|home| home.selected_path())
            .map(std::path::Path::to_path_buf);
        match path {
            Some(path) => self.request_open_map(path, true, cx),
            None => {
                self.app
                    .set_home_error(pw_i18n::t("home.error.no_maps").to_string());
                eprintln!("planeweaver: could not open the map: no map is selected");
            }
        }
        cx.notify();
    }

    /// Accept the typed path when the dialog could not open.
    ///
    /// An OpenMap request goes through the background loader; every other
    /// target keeps the synchronous application path.
    pub(crate) fn accept_typed_path(&mut self, cx: &mut Context<Self>) {
        match self.app.home_take_typed_open_map() {
            Ok(Some(path)) => self.request_open_map(path, true, cx),
            Ok(None) => {
                if let Err(error) = self.app.home_accept_typed_path() {
                    eprintln!("planeweaver: the typed path was not used: {error}");
                }
            }
            Err(error) => eprintln!("planeweaver: the typed path was not used: {error}"),
        }
        cx.notify();
    }

    /// Show the new-campaign form.
    pub(crate) fn home_new_campaign(&mut self, cx: &mut Context<Self>) {
        self.app.home_open_campaign_form();
        cx.notify();
    }

    /// Close the open campaign and return to the list.
    pub(crate) fn home_close_campaign(&mut self, cx: &mut Context<Self>) {
        self.app.home_close_campaign();
        cx.notify();
    }

    /// Ask the operating system for a path for this start-screen action.
    pub(crate) fn home_choose_path(&mut self, target: PathTarget, cx: &mut Context<Self>) {
        self.app.home_request_path(target);
        self.launch_home_dialog(cx);
        cx.notify();
    }

    /// Show a folder (or a file's folder) in the platform's file manager.
    ///
    /// The spawn runs on the background executor, never in the frame: a
    /// portal-backed file manager can take long enough to drop frames.
    pub(crate) fn reveal_in_file_manager(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let model = cx.entity();
        cx.spawn(async move |_this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { super::dialog::reveal_in_file_manager(&path) })
                .await;
            if let Err(error) = result {
                model.update(cx, |model, cx| {
                    model.app.set_home_error(error);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Open the pending system dialog once, off the UI thread.    ///
    /// rfd's portal backend blocks until the dialog closes, so it runs on
    /// GPUI's background executor; the answer comes back as a model update
    /// and is handed to `App`, exactly as the rest of the shell does.
    pub(crate) fn launch_home_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.app.home_pending_path().cloned() else {
            return;
        };
        if !request.state.is_opening() || self.home_dialog == Some(request.id) {
            return;
        }
        self.home_dialog = Some(request.id);
        let id = request.id;
        let model = cx.entity();
        cx.spawn(async move |_this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { super::dialog::choose(&request) })
                .await;
            model.update(cx, |model, cx| {
                match outcome {
                    super::dialog::DialogOutcome::Chosen(path) => {
                        match model.app.home_take_open_map(id, &path) {
                            Ok(Some(map)) => model.request_open_map(map, true, cx),
                            Ok(None) => {
                                if let Err(error) = model.app.home_path_chosen(id, &path) {
                                    eprintln!("planeweaver: the chosen path was not used: {error}");
                                }
                            }
                            Err(error) => {
                                eprintln!("planeweaver: the chosen path was not used: {error}")
                            }
                        }
                    }
                    super::dialog::DialogOutcome::ChosenMany(paths) => {
                        if let Err(error) = model.app.home_paths_chosen(id, &paths) {
                            eprintln!("planeweaver: the chosen media was not added: {error}");
                        }
                    }
                    super::dialog::DialogOutcome::Cancelled => model.app.home_path_cancelled(id),
                    super::dialog::DialogOutcome::Unavailable(reason) => {
                        model.app.home_path_unavailable(id, &reason)
                    }
                }
                model.home_dialog = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// Create the campaign the form describes.
    pub(crate) fn home_form_create(&mut self, cx: &mut Context<Self>) {
        match self.app.home_form_create() {
            Ok(()) => {}
            Err(error) => eprintln!("planeweaver: could not create the campaign: {error}"),
        }
        cx.notify();
    }
}
