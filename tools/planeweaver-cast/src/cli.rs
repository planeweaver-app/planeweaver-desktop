//! The command line.
//!
//! The tool has one job, so the flags are few. Every value has a default that
//! is right for a table, and `--help` says what the tool does *not* do.

use std::path::PathBuf;
use std::time::Duration;

/// What `planeweaver-cast` was asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    /// The map image to draw. Required.
    pub map: PathBuf,
    /// The session file to read the fog and tokens from. `None` means the
    /// default: beside the map, named after it (`session_path`).
    pub session: Option<PathBuf>,
    /// Where to send it: an address (`192.168.1.51`) or a discovered name.
    pub cast: Option<String>,
    /// Browse for receivers and print them instead of casting.
    pub discover: bool,
    /// With `--discover`, print the receivers as JSON on stdout.
    pub json: bool,
    /// How long `--discover` browses. Bounded by [`Args::browse_timeout`].
    pub discover_timeout: Duration,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// How long a receiver whose connection was lost is reconnected.
    pub reconnect: Duration,
    /// How long to wait for the receiver to connect before giving up.
    pub connect_timeout: Duration,
    /// How often the session file is checked.
    pub poll: Duration,
    /// How often an unchanged picture is re-sent, so the receiver's live
    /// media clock keeps moving. Zero means "only a change".
    pub keepalive: Duration,
    /// How long to run. `None` means until SIGINT/SIGTERM.
    pub seconds: Option<Duration>,
    /// Write the first rendered frame here, as a PNG.
    pub dump: Option<PathBuf>,
    /// Game grid square size, when the session file has no document to take
    /// the geometry from. Only affects the grid lines.
    pub grid: u32,
    /// Print the help and stop.
    pub help: bool,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            map: PathBuf::new(),
            session: None,
            cast: None,
            discover: false,
            json: false,
            discover_timeout: Duration::from_secs(4),
            width: 1280,
            height: 720,
            fps: 30,
            reconnect: Duration::from_secs(120),
            connect_timeout: Duration::from_secs(20),
            poll: Duration::from_millis(250),
            keepalive: Duration::from_millis(500),
            seconds: None,
            dump: None,
            grid: 70,
            help: false,
        }
    }
}

/// The usage text. `planeweaver-cast --help` prints it on stdout.
pub const USAGE: &str = "\
planeweaver-cast — put the players' view of a map on a television, over Cast

USAGE:
  planeweaver-cast --map FILE --cast TARGET [OPTIONS]
  planeweaver-cast --discover [--json] [--discover-timeout SECS]

ARGUMENTS:
  --map FILE            the map image to draw (required unless --discover)
  --cast TARGET         the receiver: an address (192.168.1.51) or a name found
                        by discovery. With no --cast, discovery runs and lists
                        what it found, then exits 2.

OPTIONS:
  --discover            browse for receivers and print them; needs no --map
                        and exits 0 even when nothing is found. It browses
                        mDNS from the standard port (which is what a Google
                        TV answers) as well as through tvpipe
  --json                with --discover, print the receivers as one JSON array
                        on stdout: [{\"name\": ..., \"address\": ...,
                        \"kind\": \"cast\" | \"airplay\"}]
  --discover-timeout S  how long --discover browses, 1-30 seconds (default 4;
                        values outside the range are clamped)
  --session FILE        the session file (fog and tokens). Default: beside the
                        map, named FILE.planeweaver.json. A session that does
                        not exist means a fully shrouded players' view.
  --width N             frame width in pixels, even (default 1280)
  --height N            frame height in pixels, even (default 720)
  --fps N               frame rate the receiver is told (default 30, 1-60)
  --poll-ms N           how often the session file is checked (default 250)
  --keepalive-ms N      how often an unchanged picture is re-sent so the
                        receiver's live clock keeps moving (default 500;
                        0 sends only a change, which a Cast receiver treats
                        as the stream dying)
  --reconnect SECS      how long a receiver that dropped out is reconnected
                        (default 120; 0 turns reconnecting off)
  --connect-timeout S   how long to wait for the first connection (default 20)
  --seconds N           stop after N seconds; default: run until SIGINT or
                        SIGTERM, then tear the session down cleanly
  --dump FILE           write the first rendered frame to FILE as a PNG
  --grid N              grid square size for grid lines (default 70)
  -h, --help            print this help

WHAT IT SENDS:
  The players' view: the published fog, opaque, with only the tokens the
  players may see and only once they are published. It re-renders when that
  picture changes, and sends an unchanged frame on a slow cadence (see
  --keepalive-ms) because a Cast receiver kills a stream that goes silent.

WHAT IT DOES NOT DO:
  No audio. No window capture: it renders the map itself, headless.
  --cast ADDRESS always means a Cast receiver (port 8009). --cast NAME may
  pick an AirPlay mirroring receiver, which travels the same tvpipe path, but
  there is no pairing: a receiver that wants a PIN or FairPlay is reported
  and left alone (FairPlay is out on licensing grounds, not by choice).
  Discovery needs multicast. A network that drops it still needs the
  receiver's address, which is why --cast ADDRESS is the first form above.

EXIT CODES:
  0 ok, including a --discover that found nothing
  1 usage or internal error, including a discovery failure
  2 no receiver (casting, but none was chosen)
  3 receiver or session failure
";

/// Parse the arguments. A missing value or an unknown flag is an error.
pub fn parse(args: &[String]) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let takes_value = matches!(
            arg,
            "--map"
                | "--session"
                | "--cast"
                | "--width"
                | "--height"
                | "--fps"
                | "--poll-ms"
                | "--keepalive-ms"
                | "--reconnect"
                | "--connect-timeout"
                | "--discover-timeout"
                | "--seconds"
                | "--dump"
                | "--grid"
        );
        if !takes_value {
            match arg {
                "-h" | "--help" => {
                    parsed.help = true;
                    i += 1;
                    continue;
                }
                "--discover" => {
                    parsed.discover = true;
                    i += 1;
                    continue;
                }
                "--json" => {
                    parsed.json = true;
                    i += 1;
                    continue;
                }
                other => return Err(format!("unknown argument {other:?}; try --help")),
            }
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("{arg} needs a value"))?;
        match arg {
            "--map" => parsed.map = PathBuf::from(value),
            "--session" => parsed.session = Some(PathBuf::from(value)),
            "--cast" => parsed.cast = Some(value.clone()),
            "--width" => parsed.width = number(arg, value)?,
            "--height" => parsed.height = number(arg, value)?,
            "--fps" => parsed.fps = number(arg, value)?,
            "--poll-ms" => {
                parsed.poll = Duration::from_millis(u64::from(number::<u32>(arg, value)?))
            }
            "--keepalive-ms" => {
                let ms = number::<u32>(arg, value)?;
                parsed.keepalive = if ms == 0 {
                    Duration::MAX
                } else {
                    Duration::from_millis(u64::from(ms))
                };
            }
            "--reconnect" => parsed.reconnect = Duration::from_secs(number(arg, value)?),
            "--connect-timeout" => {
                parsed.connect_timeout = Duration::from_secs(number(arg, value)?)
            }
            "--discover-timeout" => {
                parsed.discover_timeout = Duration::from_secs(number(arg, value)?)
            }
            "--seconds" => parsed.seconds = Some(Duration::from_secs(number(arg, value)?)),
            "--dump" => parsed.dump = Some(PathBuf::from(value)),
            "--grid" => parsed.grid = number(arg, value)?,
            _ => unreachable!("the flag list above and this match must agree"),
        }
        i += 2;
    }
    if parsed.json && !parsed.discover {
        return Err("--json only works with --discover".into());
    }
    if parsed.discover && parsed.cast.is_some() {
        return Err(
            "--discover finds receivers; leave out --cast and cast to a name it prints".into(),
        );
    }
    Ok(parsed)
}

fn number<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("{flag} needs a number, got {value:?}"))
}

/// The geometry a session actually uses: even, at least 2, and a sane rate.
///
/// A video encoder works in whole macroblocks, so an odd width is refused by
/// the receiver rather than quietly rounded; rounding here is the difference
/// between a picture and a black screen.
impl Args {
    pub fn video(&self) -> (u32, u32, u32) {
        let width = (self.width.max(2) & !1).max(2);
        let height = (self.height.max(2) & !1).max(2);
        let fps = self.fps.clamp(1, 60);
        (width, height, fps)
    }

    /// The poll interval, floored so a typo cannot spin a core.
    pub fn poll_interval(&self) -> Duration {
        self.poll.max(Duration::from_millis(50))
    }

    /// The baseline cadence actually used.
    ///
    /// `tvpipe` drops a frame that arrives sooner than the stream's frame
    /// rate allows, so a keepalive is never faster than one frame period of
    /// the rate the receiver was told. `0` (`Duration::MAX`) still means
    /// "only a change".
    pub fn keepalive_interval(&self) -> Duration {
        if self.keepalive == Duration::MAX {
            return Duration::MAX;
        }
        let one_frame = Duration::from_micros(1_000_000 / u64::from(self.video().2));
        self.keepalive.max(one_frame)
    }

    /// The time `--discover` is allowed to browse.
    ///
    /// The desktop Share panel asks for a short browse, so a value is never
    /// allowed to block it for minutes; the floor keeps a typo from turning
    /// discovery into a zero-second search that can find nothing.
    pub fn browse_timeout(&self) -> Duration {
        Duration::from_secs(self.discover_timeout.as_secs().clamp(1, 30))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Args, String> {
        let owned: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        parse(&owned)
    }

    #[test]
    fn the_defaults_are_a_720p_30_fps_table() {
        let args = parse_strs(&["--map", "map.png", "--cast", "192.168.1.51"]).unwrap();
        assert_eq!(args.video(), (1280, 720, 30));
        assert_eq!(args.poll_interval(), Duration::from_millis(250));
        assert_eq!(args.keepalive_interval(), Duration::from_millis(500));
        assert_eq!(args.reconnect, Duration::from_secs(120));
        assert!(args.seconds.is_none());
    }

    #[test]
    fn the_keepalive_is_configurable_and_never_faster_than_a_frame() {
        let args = parse_strs(&[
            "--map",
            "m.png",
            "--cast",
            "192.168.1.51",
            "--keepalive-ms",
            "0",
        ])
        .unwrap();
        assert_eq!(args.keepalive_interval(), Duration::MAX);

        let args = parse_strs(&[
            "--map",
            "m.png",
            "--cast",
            "192.168.1.51",
            "--keepalive-ms",
            "1000",
        ])
        .unwrap();
        assert_eq!(args.keepalive_interval(), Duration::from_secs(1));

        // At 1 fps a 200 ms cadence would be dropped by the stream.
        let args = parse_strs(&[
            "--map",
            "m.png",
            "--cast",
            "192.168.1.51",
            "--fps",
            "1",
            "--keepalive-ms",
            "200",
        ])
        .unwrap();
        assert_eq!(args.keepalive_interval(), Duration::from_secs(1));
    }

    #[test]
    fn an_odd_size_is_made_even_and_the_rate_is_clamped() {
        let mut args = Args {
            width: 1279,
            height: 1,
            fps: 200,
            ..Default::default()
        };
        assert_eq!(args.video(), (1278, 2, 60));
        args.fps = 0;
        assert_eq!(args.video().2, 1);
    }

    #[test]
    fn a_missing_value_is_an_error_not_a_default() {
        let error = parse_strs(&["--map"]).unwrap_err();
        assert!(error.contains("needs a value"), "{error}");
        let error = parse_strs(&["--width", "wide", "--map", "m.png"]).unwrap_err();
        assert!(error.contains("needs a number"), "{error}");
    }

    #[test]
    fn help_needs_no_map() {
        let args = parse_strs(&["--help"]).unwrap();
        assert!(args.help);
    }

    #[test]
    fn discover_needs_no_map_and_its_timeout_is_bounded() {
        let args = parse_strs(&["--discover"]).unwrap();
        assert!(args.discover);
        assert!(!args.json);
        assert!(args.map.as_os_str().is_empty());
        assert_eq!(args.browse_timeout(), Duration::from_secs(4));

        let args = parse_strs(&["--discover", "--json", "--discover-timeout", "0"]).unwrap();
        assert!(args.json);
        assert_eq!(args.browse_timeout(), Duration::from_secs(1));

        let args = parse_strs(&["--discover", "--discover-timeout", "999"]).unwrap();
        assert_eq!(args.browse_timeout(), Duration::from_secs(30));
    }

    #[test]
    fn json_needs_discover_and_discover_will_not_cast() {
        let error = parse_strs(&["--json"]).unwrap_err();
        assert!(error.contains("--discover"), "{error}");

        let error = parse_strs(&["--discover", "--cast", "192.168.1.51"]).unwrap_err();
        assert!(error.contains("--cast"), "{error}");
    }
}
