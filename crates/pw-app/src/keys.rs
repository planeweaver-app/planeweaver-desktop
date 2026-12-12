//! The keyboard model: the logical keys and the one handler for them.

use crate::*;

/// A logical key, in the application's own vocabulary.
///
/// The window shell translates its key events into this enum and
/// [`App::handle_key`] is the one keyboard model: GPUI calls it, and a test
/// calls it. It names the keys the application has commands for, not every
/// key a keyboard has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Q,
    S,
    Z,
    C,
    V,
    M,
    G,
    T,
    P,
    I,
    N,
    O,
    Comma,
    Escape,
    Enter,
    Tab,
    Space,
    Delete,
    Backspace,
    F2,
    F10,
    ContextMenu,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Equal,
    Minus,
    BracketLeft,
    BracketRight,
    NumpadAdd,
    NumpadSubtract,
}

/// The keyboard modifiers, as the shell last reported them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

impl App {
    /// Handle a key press, and say whether the application should quit.
    ///
    /// This is the whole keyboard model, without a window, so a headless test
    /// can drive the keys the way a DM does and the GPUI shell can deliver
    /// its keys here. The shell exits when this says so.
    ///
    /// A panel owns the keys while it is open. The library keeps its arrows
    /// and Enter; the token and settings panels keep `g`, `,`, `m` and
    /// Escape, and nothing else reaches the map. `escape` closes the front
    /// layer, in order, and with nothing open it does nothing: it never ends
    /// the session. `q` is the one key that quits. The Share popover owns
    /// only Escape: it is a floating card, not a mode, so the tools and the
    /// sheets keep working while it is open.
    pub fn handle_key(&mut self, code: Key) -> bool {
        // The app's media window floats over whichever screen opened it, so
        // it is the first layer Escape closes.
        if self.media_viewer_open() && code == Key::Escape {
            self.media_close_viewer();
            return false;
        }
        // The start screen has its own, much smaller keyboard: the arrows,
        // Enter and quitting. Every editing key is inert until a map opens,
        // which is the only transition the screen has.
        if self.screen == crate::Screen::Home {
            return self.handle_home_key(code);
        }
        // The Share popover owns Escape while it is open; every other key
        // still belongs to the map and the sheets, so the picker never makes
        // the rest of the deck inert. Without the Escape arm, it would quit
        // with the popover in front.
        if self.share.open && code == Key::Escape {
            self.close_share();
            return false;
        }
        if self.library_open {
            match code {
                Key::Escape | Key::M => self.close_library(),
                Key::G => self.open_tokens(),
                Key::Comma => self.open_settings(),
                Key::I => self.open_media(),
                Key::N => self.open_notes_panel(),
                Key::ArrowUp => self.library_move(-1),
                Key::ArrowDown => self.library_move(1),
                Key::Enter => {
                    let _ = self.open_selected_map();
                }
                _ => {}
            }
            return false;
        }
        if self.tokens_open
            || self.settings_open
            || self.media_open
            || self.notes_open
            || self.characters_open
        {
            // The Notes panel's own layers close first: Escape dismisses the
            // menu, the confirmation or the rename form, and only an Escape
            // with none of them in front closes the sheet.
            if self.notes_open && code == Key::Escape && self.notes_panel_dismiss_overlay() {
                return false;
            }
            match code {
                // A media menu is frontmost while it is open: Escape closes
                // the menu, not the sheet behind it, exactly as it does on
                // the start screen's tab.
                Key::Escape if self.media.menu.is_some() => self.media_close_menu(),
                Key::Escape => self.close_panels(),
                Key::I => {
                    if self.media_open {
                        self.close_media();
                    } else {
                        self.open_media();
                    }
                }
                Key::ArrowUp if self.media_open => self.media_move(-1),
                Key::ArrowDown if self.media_open => self.media_move(1),
                Key::Backspace if self.media_open => self.media_go_up(),
                Key::Enter if self.media_open => {
                    let _ = self.media_activate();
                }
                // The sheet's selection has the tab's own row actions: Delete
                // asks to trash the selected item, and the context-menu key
                // (or Shift+F10) opens the row menu for the keyboard.
                Key::Delete if self.media_open => {
                    if let Some(crate::MediaRow::Item { relative, .. }) =
                        self.media.selected_row().cloned()
                    {
                        self.media_request_delete(&relative);
                    }
                }
                Key::ContextMenu if self.media_open => {
                    self.media_open_selected_menu();
                }
                Key::F10 if self.media_open && self.modifiers.shift => {
                    self.media_open_selected_menu();
                }
                Key::ArrowUp if self.notes_open => self.notes_panel_move(-1),
                Key::ArrowDown if self.notes_open => self.notes_panel_move(1),
                Key::Enter if self.notes_open => {
                    let _ = self.notes_panel_activate();
                }
                Key::N => {
                    if self.notes_open {
                        self.close_notes_panel();
                    } else {
                        self.open_notes_panel();
                    }
                }
                Key::G => {
                    if self.tokens_open {
                        self.close_tokens();
                    } else {
                        self.open_tokens();
                    }
                }
                Key::C if !self.modifiers.control => {
                    if self.characters_open {
                        self.close_characters();
                    } else {
                        self.open_characters();
                    }
                }
                Key::Comma => {
                    if self.settings_open {
                        self.close_settings();
                    } else {
                        self.open_settings();
                    }
                }
                Key::M => self.open_library(),
                _ => {}
            }
            return false;
        }
        match code {
            // The panels. `m` is the library, `g` the token gallery and `,`
            // the settings; none of them is a tool, view or file key.
            Key::M => {
                self.open_library();
                return false;
            }
            Key::G => {
                self.open_tokens();
                return false;
            }
            Key::Comma => {
                self.open_settings();
                return false;
            }
            Key::I => {
                self.open_media();
                return false;
            }
            Key::N => {
                self.open_notes_panel();
                return false;
            }
            // Escape closes the layer in front of the map; with nothing open
            // it does nothing at all. It never ends the session: `q` does.
            Key::Escape => {}
            Key::Q => {
                self.save_session();
                return true;
            }
            // Ctrl+C and Ctrl+V are the token selection's own clipboard.
            // The tokens are copied as document state, and a paste makes new
            // ids, so a copy can be pasted many times without one token
            // standing for two places.
            Key::C if self.modifiers.control => {
                self.copy_selected_tokens();
            }
            Key::V if self.modifiers.control => {
                self.paste_tokens();
            }
            // Plain `c` is the Characters panel: the same key the strip's
            // button names. Ctrl+C is the selection's clipboard above, so
            // the two never share a press.
            Key::C => {
                self.open_characters();
                return false;
            }
            // Delete and Backspace remove the whole selection in one
            // document change and one undo step (ADR 0014).
            Key::Delete | Key::Backspace => {
                self.delete_selected_tokens();
            }
            // Ctrl+S publishes to the players, which is what the
            // upstream application does. It comes before the plain `s`,
            // because a match arm that matches everything would make the
            // guarded one unreachable.
            Key::S if self.modifiers.control => {
                self.publish_to_players();
            }
            Key::S => self.save_session(),
            // Ctrl+Tab switches between the DM's view and the player's.
            Key::Tab if self.modifiers.control => {
                self.toggle_player_view();
            }
            // Undo, on the key a DM expects it on: the last thing they did,
            // fog or token, in the order it happened. Both domains' undo is
            // a new edit with a later timestamp, so it wins the merge
            // against the edit it undoes - which is why it is worth having
            // at all.
            //
            // There is no redo, so Ctrl+Shift+Z is deliberately inert
            // rather than a second way to undo: a key that claims to redo
            // and reverses an edit instead would be worse than no key.
            Key::Z if self.modifiers.control && !self.modifiers.shift => self.undo(),
            // Publishing to the players by hand. The desktop fork
            // publishes when a stroke ends, so this is for the DM who
            // wants to show something before they have finished painting
            // it - and for a session with no player window, where nothing
            // else publishes.
            Key::Enter => {
                self.publish_to_players();
            }
            // The one key that matters: the DM's view and the player's
            // view, with the fog's opacity changing between them.
            Key::Space | Key::P => {
                self.toggle_player_view();
            }
            // The number keys pick a tool, the way the legacy
            // application's palette does. The tool owns its key, so the
            // palette and the keyboard cannot drift apart.
            code if Tool::ALL.iter().any(|tool| tool.key() == code) => {
                if let Some(tool) = Tool::ALL.iter().find(|tool| tool.key() == code) {
                    self.set_tool(*tool);
                }
            }
            Key::ArrowLeft => self.pan(-50.0, 0.0),
            Key::ArrowRight => self.pan(50.0, 0.0),
            Key::ArrowUp => self.pan(0.0, -50.0),
            Key::ArrowDown => self.pan(0.0, 50.0),
            Key::Equal | Key::NumpadAdd => self.zoom(1.1),
            Key::Minus | Key::NumpadSubtract => self.zoom(1.0 / 1.1),
            Key::BracketLeft => self.brush_size(1.0 / 1.25),
            Key::BracketRight => self.brush_size(1.25),
            // Cycle the token image. A DM who has token art beside the
            // map should not have to restart the application to use it.
            Key::T => self.cycle_token_image(),
            _ => {}
        }
        false
    }
}
