//! Input translation: a GPUI key as the application's own key.

/// The application key a GPUI keystroke names.
///
/// The keys are the README's table. Everything after this translation is
/// [`App::handle_key`], the one keyboard model, so a key cannot mean two
/// things.
pub(crate) fn key_code(key: &str) -> Option<crate::Key> {
    use crate::Key;
    Some(match key {
        "1" => Key::Digit1,
        "2" => Key::Digit2,
        "3" => Key::Digit3,
        "4" => Key::Digit4,
        "5" => Key::Digit5,
        "6" => Key::Digit6,
        "7" => Key::Digit7,
        "8" => Key::Digit8,
        "q" => Key::Q,
        "s" => Key::S,
        "z" => Key::Z,
        "c" => Key::C,
        "v" => Key::V,
        "m" => Key::M,
        "g" => Key::G,
        "t" => Key::T,
        "p" => Key::P,
        "i" => Key::I,
        "n" => Key::N,
        "o" => Key::O,
        "," => Key::Comma,
        "escape" => Key::Escape,
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "delete" => Key::Delete,
        "backspace" => Key::Backspace,
        "f2" => Key::F2,
        "f10" => Key::F10,
        "menu" | "contextmenu" => Key::ContextMenu,
        "arrowleft" => Key::ArrowLeft,
        "arrowright" => Key::ArrowRight,
        "arrowup" => Key::ArrowUp,
        "arrowdown" => Key::ArrowDown,
        "=" | "+" => Key::Equal,
        "-" => Key::Minus,
        "[" => Key::BracketLeft,
        "]" => Key::BracketRight,
        "numpadadd" => Key::NumpadAdd,
        "numpadsubtract" => Key::NumpadSubtract,
        _ => return None,
    })
}
