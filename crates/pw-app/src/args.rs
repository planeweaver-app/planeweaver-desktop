//! The command line: the flags the binary accepts and what they mean.

use std::path::PathBuf;

/// The usage line, in one place so that `--help` and a mistake agree.
pub const USAGE: &str = "usage: planeweaver [MAP-IMAGE] [--grid N] [--maps DIR] [--player-view] \
[--player-window] [--token IMAGE] [--shell gpui] [--list-displays] [--capture DISPLAY] \
[--list-extensions DIR] [--dump FILE] [--version]
       GPUI is the only shell; `--shell gpui` is accepted for older scripts. `--dump` renders the \
map and its fog offscreen and has no chrome. `--list-extensions` needs a build with \
`--features wasm-extensions`. `--version` prints the version Cargo compiled in.";

pub struct Args {
    /// A map image to open, if one was given.
    pub image: Option<PathBuf>,
    /// The gameplay grid's square size, in map-image pixels.
    pub grid: u32,
    /// Extra directories the map library scans, in the order given.
    ///
    /// The library always knows the directory of the map that is open and a
    /// `maps` directory beside it. `--maps DIR` is for everything else: a
    /// campaign folder, a shared drive, the DM's whole collection. It is
    /// repeatable because one directory is rarely the whole collection.
    ///
    /// With `--maps` and no map image, the application starts with the
    /// library open: there is no map to show yet, so the list is the
    /// obvious first screen.
    pub maps: Vec<PathBuf>,
    /// Whether to start in the player view.
    pub player_view: bool,
    /// Whether to open the second, player-facing window.
    ///
    /// That window is what a tabletop projector shows: the same map and the
    /// published fog, through the map's own `PlayerView` and its own window
    /// aspect. It is separate from `player_view`, which only decides what
    /// the DM's own window draws.
    pub player_window: bool,
    /// An image to draw new tokens with.
    ///
    /// A token with an image is drawn as that image; a token without one
    /// is a marker, a plain disc.
    pub token_image: Option<PathBuf>,
    /// List the screens the application can capture onto, and stop.
    ///
    /// The list is what a DM picks the projector from, so it is a
    /// command of its own rather than something buried in a menu.
    pub list_displays: bool,
    /// Capture one frame from a screen, as a PNG, and stop.
    ///
    /// The connector name is the one `list_displays` prints.
    pub capture: Option<String>,
    /// Load every extension in a directory, print the outcome, and stop.
    ///
    /// The loader is real only in a build with `--features wasm-extensions`;
    /// without it the manifests are still validated and the command says the
    /// build cannot instantiate modules.
    pub list_extensions: Option<PathBuf>,
    /// A file to write the offscreen map and fog to, as a PNG.
    ///
    /// The picture is drawn by the same renderer the window uses, at
    /// `PLANEWEAVER_DUMP_SIZE` (or 1280x720), and has no chrome: GPUI
    /// exposes no surface readback. It exists because a Wayland compositor
    /// will not let an outside program read the screen, and a verification
    /// needs a picture.
    pub dump: Option<PathBuf>,
}

impl Args {
    /// Whether this run opens on the start screen.
    ///
    /// An ordinary run has no map to show yet: no image, no `--maps` and
    /// nothing that asks for the map-or-player view the sample map stands in
    /// for. A map path opens that map, `--maps` keeps its library-first
    /// behaviour, `--player-view`/`--player-window` keep the sample map, and
    /// `--dump` renders a map offscreen. Only the bare run and its dev flags
    /// land here.
    pub fn starts_at_home(&self) -> bool {
        self.image.is_none()
            && self.maps.is_empty()
            && self.dump.is_none()
            && !self.player_view
            && !self.player_window
    }

    /// Parse the command line. `Ok(None)` means `--help` was asked for.
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Option<Self>, String> {
        let mut parsed = Self {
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
        };
        let mut args = args.peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--grid" => {
                    let value = args.next().ok_or("--grid needs a number")?;
                    parsed.grid = value
                        .parse()
                        .map_err(|_| format!("--grid: {value} is not a number"))?;
                }
                "--maps" => {
                    let value = args.next().ok_or("--maps needs a directory")?;
                    parsed.maps.push(PathBuf::from(value));
                }
                "--list-displays" => parsed.list_displays = true,
                "--list-extensions" => {
                    let value = args.next().ok_or("--list-extensions needs a directory")?;
                    parsed.list_extensions = Some(PathBuf::from(value));
                }
                "--capture" => {
                    let value = args.next().ok_or("--capture needs a display name")?;
                    parsed.capture = Some(value);
                }
                "--token" => {
                    let value = args.next().ok_or("--token needs a file name")?;
                    parsed.token_image = Some(PathBuf::from(value));
                }
                "--dump" => {
                    let value = args.next().ok_or("--dump needs a file name")?;
                    parsed.dump = Some(PathBuf::from(value));
                }
                "--player-view" => parsed.player_view = true,
                "--player-window" => parsed.player_window = true,
                "--shell" => {
                    let value = args.next().ok_or("--shell needs a shell name")?;
                    match value.as_str() {
                        // Accepted for scripts written while there were two
                        // shells. It selects the only one there is.
                        "gpui" => {}
                        "winit" => {
                            return Err(
                                "--shell winit: the winit shell was removed; GPUI is the only \
                                 shell"
                                    .to_string(),
                            )
                        }
                        _ => return Err(format!("--shell: {value} is not gpui")),
                    }
                }
                "--help" | "-h" => return Ok(None),
                other if other.starts_with('-') => return Err(format!("unknown option: {other}")),
                other => parsed.image = Some(PathBuf::from(other)),
            }
        }
        Ok(Some(parsed))
    }
}
