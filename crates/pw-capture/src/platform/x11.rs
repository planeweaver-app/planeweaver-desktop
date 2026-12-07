//! X11 display enumeration and capture.
//!
//! Enumeration uses the RandR extension through `x11rb`:
//! `randr::get_monitors` returns every monitor with its position in the
//! virtual desktop, its size and whether it is the primary output. The
//! monitor's name atom is resolved to the connector name the desktop shows
//! (`HDMI-1`, `DP-3`), which is what `--capture` and the display list use.
//! A server without RandR, or one that has no monitors configured, falls back
//! to the root window as a single `screen-0` display so enumeration never
//! comes back empty for a server that can be read.
//!
//! Capture reads a rectangle of the root window with the X11 image protocol.
//! Two paths exist:
//!
//! 1. **MIT-SHM** (`shm::get_image`): the server writes the pixels straight
//!    into a shared-memory segment the client maps, so the frame does not
//!    travel over the X socket. This needs the SHM extension at version 1.2
//!    (the version that accepts a passed file descriptor through
//!    `AttachFd`) and a local server.
//! 2. **Plain `GetImage`**: works everywhere, including a remote server and
//!    an old SHM extension, at the cost of one large reply.
//!
//! `PLANEWEAVER_X11_FORCE_GETIMAGE=1` skips the shared-memory path. It is how
//! the fallback is exercised on a server that does support SHM.
//!
//! Both paths produce the server's native ZPixmap: BGRX on the usual
//! little-endian 24-bit TrueColor screen, and the same bytes with a
//! meaningful (or ignored) fourth byte on a 32-bit visual. The conversion
//! below decodes each pixel through the visual's red/green/blue masks rather
//! than assuming a byte order, emits tightly packed RGBA, and forces alpha to
//! `0xff` because a screen capture is opaque — the fourth byte of a 24-bit
//! visual is padding, not transparency.
//!
//! `GetImage` returns rows top-to-bottom; there is no y-flip to apply, and
//! none is invented here. RandR already reports a rotated output's rectangle
//! in root coordinates, so rotation needs no special case: the server returns
//! the same upright pixels a screenshot tool would.
//!
//! The cursor is **not** part of a root-window `GetImage`: the server keeps
//! the cursor sprite out of the framebuffer it reads. `captures_cursor` is
//! therefore false, unlike the wlroots screencopy backend which asks the
//! compositor to overlay it.

use crate::{Capabilities, CaptureBackend, CaptureError, CapturedFrame, Display, DisplayId};

/// The X11 capture backend.
pub struct X11Backend;

impl X11Backend {
    pub fn new() -> Self {
        Self
    }
}

impl Default for X11Backend {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureBackend for X11Backend {
    fn name(&self) -> &'static str {
        "x11"
    }

    fn probe(&self) -> Result<Capabilities, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let display = std::env::var("DISPLAY").ok();
            linux::probe_display(display.as_deref())
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn displays(&self) -> Result<Vec<Display>, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let display = std::env::var("DISPLAY").ok();
            linux::enumerate(display.as_deref())
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            Err(CaptureError::NotSupported)
        }
    }

    fn capture(&self, display: DisplayId) -> Result<CapturedFrame, CaptureError> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let name = std::env::var("DISPLAY").ok();
            linux::capture(name.as_deref(), display)
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            let _ = display;
            Err(CaptureError::NotSupported)
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    use std::borrow::Cow;
    use std::os::fd::OwnedFd;

    use x11rb::connection::{Connection, RequestConnection};
    use x11rb::errors::{ConnectionError, ReplyError, ReplyOrIdError};
    use x11rb::image::{BitsPerPixel, Image, ImageOrder, PixelLayout, ScanlinePad};
    use x11rb::protocol::randr::{self, ConnectionExt as _};
    use x11rb::protocol::shm::{self, ConnectionExt as _};
    use x11rb::protocol::xproto::{
        self, ConnectionExt as _, ImageFormat, Screen, Visualid, Visualtype,
    };
    use x11rb::protocol::ErrorKind;
    use x11rb::rust_connection::RustConnection;

    use crate::platform::display_id_for_name;
    use crate::{Bounds, Capabilities, CaptureError, CapturedFrame, Display, DisplayId};

    /// Probe the server named by `DISPLAY`.
    ///
    /// Returning `NotSupported` when `DISPLAY` is absent is the only case in
    /// which this backend does not exist here. A server that is named but
    /// cannot be reached, or one that connects and then refuses the read, is
    /// an error with the real reason in it — the registry records that reason
    /// and moves on instead of claiming the backend worked.
    pub(super) fn probe_display(display: Option<&str>) -> Result<Capabilities, CaptureError> {
        let display = usable_display(display)?;
        let (connection, screen_num) = connect(display)?;
        let screen = screen_of(&connection, screen_num)?;
        if screen.width_in_pixels == 0 || screen.height_in_pixels == 0 || screen.root_depth == 0 {
            return Err(CaptureError::Failed(
                "the X11 screen has no root window to read".into(),
            ));
        }

        // Reading one pixel is the cheapest proof that this server actually
        // hands out screen contents. XWayland advertises RandR and reports a
        // monitor, yet refuses reads of its root window: a probe that only
        // connected would recommend a backend that cannot capture.
        let reply = xproto::get_image(
            &connection,
            ImageFormat::Z_PIXMAP,
            screen.root,
            0,
            0,
            1,
            1,
            !0,
        )
        .map_err(map_connection)?
        .reply()
        .map_err(map_reply)?;
        if reply.depth == 0 {
            return Err(CaptureError::Failed(
                "the X11 server returned an image with no depth".into(),
            ));
        }

        Ok(Capabilities {
            can_capture: true,
            // Any rectangle of the root window can be read, so several
            // displays can be captured one after another.
            can_capture_multiple: true,
            // Root-window GetImage does not include the cursor sprite.
            captures_cursor: false,
            // X11 has no consent dialog.
            requires_user_consent: false,
        })
    }

    /// Enumerate the RandR monitors, with the root screen as a fallback.
    pub(super) fn enumerate(display: Option<&str>) -> Result<Vec<Display>, CaptureError> {
        let display = usable_display(display)?;
        let (connection, screen_num) = connect(display)?;
        let screen = screen_of(&connection, screen_num)?;

        let mut displays = randr_monitors(&connection, screen);
        if displays.is_empty() {
            displays.push(screen_display(screen));
        }
        displays.sort_by(|left, right| left.name.cmp(&right.name));
        normalize_primary(&mut displays);
        Ok(displays)
    }

    /// Capture one root-window rectangle, preferring the shared-memory path.
    pub(super) fn capture(
        display: Option<&str>,
        id: DisplayId,
    ) -> Result<CapturedFrame, CaptureError> {
        let display = usable_display(display)?;
        let (connection, screen_num) = connect(display)?;
        let screen = screen_of(&connection, screen_num)?;

        let mut displays = randr_monitors(&connection, screen);
        if displays.is_empty() {
            displays.push(screen_display(screen));
        }
        let target = displays
            .iter()
            .find(|candidate| candidate.id == id)
            .ok_or_else(|| {
                CaptureError::Failed(format!(
                    "display {id:?} is no longer listed by the X server; it may have been unplugged"
                ))
            })?;

        let region = capture_region(
            &target.bounds,
            (screen.width_in_pixels, screen.height_in_pixels),
        )?;

        // A way to exercise the documented fallback on a server that does
        // have MIT-SHM. Anything but an explicit "on" leaves SHM enabled.
        let mut shm_error = None;
        if force_getimage() {
            tracing::debug!("PLANEWEAVER_X11_FORCE_GETIMAGE is set; using plain GetImage");
        } else {
            match shm_capture(&connection, screen, region, id) {
                Ok(frame) => {
                    tracing::debug!(
                        width = frame.width,
                        height = frame.height,
                        "captured the X11 rectangle through MIT-SHM"
                    );
                    return Ok(frame);
                }
                Err(error) => {
                    tracing::debug!(
                        error = %error,
                        "the MIT-SHM capture path is unavailable; using plain GetImage"
                    );
                    shm_error = Some(error);
                }
            }
        }

        plain_capture(&connection, screen, region, id)
            .inspect(|frame| {
                tracing::debug!(
                    width = frame.width,
                    height = frame.height,
                    "captured the X11 rectangle through plain GetImage"
                );
            })
            .map_err(|plain_error| match (plain_error, shm_error) {
                (CaptureError::Failed(message), Some(shm_error)) => CaptureError::Failed(format!(
                    "{message} (the shared-memory path also failed: {shm_error})"
                )),
                (other, _) => other,
            })
    }

    /// Whether the plain `GetImage` path was explicitly requested.
    fn force_getimage() -> bool {
        std::env::var("PLANEWEAVER_X11_FORCE_GETIMAGE")
            .map(|value| matches!(value.trim(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false)
    }

    /// The server named by `DISPLAY`, or `NotSupported`.
    fn usable_display(display: Option<&str>) -> Result<&str, CaptureError> {
        display
            .map(str::trim)
            .filter(|display| !display.is_empty())
            .ok_or(CaptureError::NotSupported)
    }

    fn connect(display: &str) -> Result<(RustConnection, usize), CaptureError> {
        // `x11rb` forms a TCP port as `6000 + display` in a `u16`; a DISPLAY
        // such as `:65534` overflows that addition and panics in a debug
        // build before any connection is attempted. A backend that must never
        // take the application down has to reject that string itself.
        if !display_has_a_valid_tcp_port(display) {
            return Err(CaptureError::Failed(format!(
                "the X11 display {display:?} has a display number too large for an X11 TCP port"
            )));
        }
        x11rb::connect(Some(display)).map_err(|error| {
            CaptureError::Failed(format!(
                "cannot connect to the X11 display {display:?}: {error}"
            ))
        })
    }

    /// Whether `x11rb` can turn this display string into connection addresses
    /// without overflowing the TCP port addition.
    fn display_has_a_valid_tcp_port(display: &str) -> bool {
        // A direct socket path carries no display number.
        if display.starts_with('/') || display.starts_with("unix:") {
            return true;
        }
        let Some((_, after_host)) = display.rsplit_once(':') else {
            // No colon at all: the parser reports this as malformed.
            return true;
        };
        let number = after_host.split('.').next().unwrap_or_default();
        match number.parse::<u16>() {
            Ok(number) => u32::from(number) + 6000 <= u32::from(u16::MAX),
            // Not a number: the parser reports this as malformed.
            Err(_) => true,
        }
    }

    fn screen_of(connection: &RustConnection, screen_num: usize) -> Result<&Screen, CaptureError> {
        connection.setup().roots.get(screen_num).ok_or_else(|| {
            CaptureError::Failed(format!("the X11 server has no screen {screen_num}"))
        })
    }

    /// The RandR monitor list, or an empty list when RandR says nothing.
    ///
    /// An absent or failing RandR extension is not fatal: the root screen is
    /// still readable, and one whole-screen display is better than none.
    fn randr_monitors(connection: &RustConnection, screen: &Screen) -> Vec<Display> {
        let reply = match connection.randr_get_monitors(screen.root, true) {
            Ok(cookie) => match cookie.reply() {
                Ok(reply) => reply,
                Err(error) => {
                    tracing::debug!(
                        error = %error,
                        "X11 RandR monitor enumeration failed; using the root screen"
                    );
                    return Vec::new();
                }
            },
            Err(error) => {
                tracing::debug!(
                    error = %error,
                    "X11 RandR is not available; using the root screen"
                );
                return Vec::new();
            }
        };

        let mut displays = Vec::with_capacity(reply.monitors.len());
        for (index, monitor) in reply.monitors.iter().enumerate() {
            // A monitor with no area is an output that is configured but
            // turned off. It cannot be captured, so it is not offered.
            if monitor.width == 0 || monitor.height == 0 {
                continue;
            }
            let name =
                atom_name(connection, monitor.name).unwrap_or_else(|| format!("monitor-{index}"));
            displays.push(display_from_monitor(name, monitor));
        }
        displays
    }

    /// The monitor's name atom, e.g. `HDMI-1`.
    fn atom_name(connection: &RustConnection, atom: u32) -> Option<String> {
        if atom == x11rb::NONE {
            return None;
        }
        let reply = connection.get_atom_name(atom).ok()?.reply().ok()?;
        let name = String::from_utf8_lossy(&reply.name).trim().to_owned();
        (!name.is_empty()).then_some(name)
    }

    /// Map a RandR monitor to the trait's `Display`.
    fn display_from_monitor(name: String, monitor: &randr::MonitorInfo) -> Display {
        Display {
            id: display_id_for_name(&name),
            name,
            bounds: Bounds {
                x: i32::from(monitor.x),
                y: i32::from(monitor.y),
                width: u32::from(monitor.width),
                height: u32::from(monitor.height),
            },
            // X11 exposes the desktop coordinate space in root pixels.
            // Fractional scaling above that is a toolkit convention, not a
            // property of the server, so there is no ratio to report.
            scale_factor: 1.0,
            primary: monitor.primary,
        }
    }

    /// The whole root window, for a server with no RandR monitors.
    fn screen_display(screen: &Screen) -> Display {
        let name = "screen-0".to_owned();
        Display {
            id: display_id_for_name(&name),
            name,
            bounds: Bounds {
                x: 0,
                y: 0,
                width: u32::from(screen.width_in_pixels.max(1)),
                height: u32::from(screen.height_in_pixels.max(1)),
            },
            scale_factor: 1.0,
            primary: true,
        }
    }

    /// Leave exactly one display marked as primary.
    ///
    /// RandR normally marks one, but a server with automatic monitors may
    /// mark none, and a hand-configured set may mark several. The list the
    /// application consumes promises exactly one.
    fn normalize_primary(displays: &mut [Display]) {
        if displays.is_empty() {
            return;
        }
        let primary = displays
            .iter()
            .position(|display| display.primary)
            .unwrap_or(0);
        for (index, display) in displays.iter_mut().enumerate() {
            display.primary = index == primary;
        }
    }

    /// The rectangle of the root window that belongs to a display.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Region {
        x: i16,
        y: i16,
        width: u16,
        height: u16,
    }

    /// Clamp a display's bounds to the root window.
    ///
    /// A monitor can be reported partly or wholly outside the root (a stale
    /// RandR configuration, or a monitor whose mode is larger than the
    /// screen). `GetImage` outside the drawable is a `BadMatch`, so the
    /// rectangle is intersected with the root instead of being sent as-is.
    fn capture_region(bounds: &Bounds, root: (u16, u16)) -> Result<Region, CaptureError> {
        let root_width = i64::from(root.0);
        let root_height = i64::from(root.1);
        let left = i64::from(bounds.x).clamp(0, root_width);
        let top = i64::from(bounds.y).clamp(0, root_height);
        let right = (i64::from(bounds.x) + i64::from(bounds.width)).clamp(0, root_width);
        let bottom = (i64::from(bounds.y) + i64::from(bounds.height)).clamp(0, root_height);

        if right <= left || bottom <= top {
            return Err(CaptureError::Failed(
                "the display's rectangle does not overlap the X11 root window".into(),
            ));
        }

        let width = u16::try_from(right - left).map_err(|_| {
            CaptureError::Failed("the capture rectangle is too wide for X11".into())
        })?;
        let height = u16::try_from(bottom - top).map_err(|_| {
            CaptureError::Failed("the capture rectangle is too tall for X11".into())
        })?;
        let x = i16::try_from(left).map_err(|_| {
            CaptureError::Failed("the capture rectangle starts too far right".into())
        })?;
        let y = i16::try_from(top).map_err(|_| {
            CaptureError::Failed("the capture rectangle starts too far down".into())
        })?;

        Ok(Region {
            x,
            y,
            width,
            height,
        })
    }

    /// Capture through MIT-SHM.
    fn shm_capture(
        connection: &RustConnection,
        screen: &Screen,
        region: Region,
        id: DisplayId,
    ) -> Result<CapturedFrame, CaptureError> {
        if connection
            .extension_information(shm::X11_EXTENSION_NAME)
            .map_err(map_connection)?
            .is_none()
        {
            return Err(CaptureError::NotSupported);
        }

        let version = connection
            .shm_query_version()
            .map_err(map_connection)?
            .reply()
            .map_err(map_reply)?;
        // AttachFd — passing a file descriptor instead of a System V segment
        // id — arrived in SHM 1.2. Without it this path cannot work with a
        // memfd, and plain GetImage is the correct fallback.
        if (version.major_version, version.minor_version) < (1, 2) {
            return Err(CaptureError::NotSupported);
        }

        let format = pixmap_format(&connection.setup().pixmap_formats, screen.root_depth)
            .ok_or_else(|| {
                CaptureError::Failed(format!(
                    "the X11 server has no pixmap format for depth {}",
                    screen.root_depth
                ))
            })?;
        let pad = ScanlinePad::try_from(format.scanline_pad).map_err(|_| {
            CaptureError::Failed(format!(
                "the X11 scanline padding {} is not a multiple of 8",
                format.scanline_pad
            ))
        })?;
        let bits_per_pixel = BitsPerPixel::try_from(format.bits_per_pixel).map_err(|_| {
            CaptureError::Failed(format!(
                "the X11 server uses {} bits per pixel, which is unsupported",
                format.bits_per_pixel
            ))
        })?;
        let byte_order = ImageOrder::try_from(connection.setup().image_byte_order)
            .map_err(|_| CaptureError::Failed("the X11 image byte order is unknown".into()))?;

        let stride = scanline_stride(region.width, bits_per_pixel, pad);
        let size = stride
            .checked_mul(usize::from(region.height))
            .ok_or_else(|| CaptureError::Failed("the capture rectangle is too large".into()))?;
        if size == 0 {
            return Err(CaptureError::Failed(
                "the capture rectangle has no pixels".into(),
            ));
        }

        let fd =
            rustix::fs::memfd_create("planeweaver-x11-capture", rustix::fs::MemfdFlags::CLOEXEC)
                .map_err(|error| {
                    CaptureError::Failed(format!("cannot create the shared-memory buffer: {error}"))
                })?;
        rustix::fs::ftruncate(&fd, size as u64).map_err(|error| {
            CaptureError::Failed(format!("cannot size the shared-memory buffer: {error}"))
        })?;

        // Map before donating the descriptor to the server: the mapping keeps
        // the memory alive after the file descriptor is gone.
        let file = std::fs::File::from(fd);
        let mapping = unsafe { memmap2::MmapMut::map_mut(&file) }.map_err(|error| {
            CaptureError::Failed(format!("cannot map the shared-memory buffer: {error}"))
        })?;

        let segment: shm::Seg = connection.generate_id().map_err(map_id)?;
        connection
            .shm_attach_fd(segment, OwnedFd::from(file), false)
            .map_err(map_connection)?;
        connection.flush().map_err(map_connection)?;

        let reply = connection
            .shm_get_image(
                screen.root,
                region.x,
                region.y,
                region.width,
                region.height,
                !0,
                ImageFormat::Z_PIXMAP.into(),
                segment,
                0,
            )
            .map_err(map_connection)?
            .reply()
            .map_err(map_reply)?;
        // Best effort: the connection is per-capture and the server releases
        // the segment when it closes, so a detach failure changes nothing.
        let _ = connection.shm_detach(segment);

        let written = usize::try_from(reply.size)
            .map_err(|_| CaptureError::Failed("the shared-memory image is too large".into()))?;
        if written > mapping.len() {
            return Err(CaptureError::Failed(format!(
                "the X server wrote {written} bytes into a {}-byte shared-memory buffer",
                mapping.len()
            )));
        }

        let image = Image::new(
            region.width,
            region.height,
            pad,
            reply.depth,
            bits_per_pixel,
            byte_order,
            Cow::Borrowed(&mapping[..written]),
        )
        .map_err(|error| {
            CaptureError::Failed(format!("the shared-memory image is malformed: {error}"))
        })?;

        let visual = visual_for(screen, reply.visual, reply.depth)?;
        let layout = PixelLayout::from_visual_type(*visual).map_err(|_| {
            CaptureError::Failed(format!(
                "the X11 visual {:#x} at depth {} has no usable RGB masks",
                visual.visual_id, reply.depth
            ))
        })?;
        let pixels = rgba_from_image(&image, layout)?;

        Ok(CapturedFrame {
            display: id,
            pixels,
            width: u32::from(region.width),
            height: u32::from(region.height),
        })
    }

    /// Capture through the core `GetImage` request.
    fn plain_capture(
        connection: &RustConnection,
        screen: &Screen,
        region: Region,
        id: DisplayId,
    ) -> Result<CapturedFrame, CaptureError> {
        let (image, visual_id) = Image::get(
            connection,
            screen.root,
            region.x,
            region.y,
            region.width,
            region.height,
        )
        .map_err(map_reply)?;

        let visual = visual_for(screen, visual_id, image.depth())?;
        let layout = PixelLayout::from_visual_type(*visual).map_err(|_| {
            CaptureError::Failed(format!(
                "the X11 visual {:#x} at depth {} has no usable RGB masks",
                visual.visual_id,
                image.depth()
            ))
        })?;
        let pixels = rgba_from_image(&image, layout)?;

        Ok(CapturedFrame {
            display: id,
            pixels,
            width: u32::from(region.width),
            height: u32::from(region.height),
        })
    }

    /// The pixmap format the server uses for a depth.
    fn pixmap_format(formats: &[xproto::Format], depth: u8) -> Option<&xproto::Format> {
        formats.iter().find(|format| format.depth == depth)
    }

    /// Row stride in bytes, padded as the X11 format requires.
    fn scanline_stride(width: u16, bits_per_pixel: BitsPerPixel, pad: ScanlinePad) -> usize {
        let bits = usize::from(width) * usize::from(bits_per_pixel);
        let pad = usize::from(pad);
        bits.div_ceil(pad) * (pad / 8)
    }

    /// The visual the server reported, from the screen's allowed depths.
    fn visual_for(
        screen: &Screen,
        visual_id: Visualid,
        depth: u8,
    ) -> Result<&Visualtype, CaptureError> {
        let wanted = if visual_id == x11rb::NONE {
            screen.root_visual
        } else {
            visual_id
        };
        for allowed in &screen.allowed_depths {
            for visual in &allowed.visuals {
                if visual.visual_id == wanted {
                    return Ok(visual);
                }
            }
        }
        Err(CaptureError::Failed(format!(
            "the X server reported visual {wanted:#x} at depth {depth}, \
             which is not in the screen's formats"
        )))
    }

    /// Convert a server-native image to tightly packed RGBA.
    ///
    /// `Image::get_pixel` already accounts for the server's byte order and
    /// the scanline padding, so the conversion only has to apply the visual's
    /// channel masks. Alpha is forced opaque: the pad byte of a 24-bit visual
    /// (BGRX) is not transparency, and an X11 screen has no alpha channel to
    /// preserve.
    fn rgba_from_image(image: &Image<'_>, layout: PixelLayout) -> Result<Vec<u8>, CaptureError> {
        let width = usize::from(image.width());
        let height = usize::from(image.height());
        if width == 0 || height == 0 {
            return Err(CaptureError::Failed(
                "the X11 server returned an empty image".into(),
            ));
        }
        let length = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| CaptureError::Failed("the captured image is too large".into()))?;

        let mut rgba = vec![0u8; length];
        for y in 0..height {
            for x in 0..width {
                let pixel = image.get_pixel(x as u16, y as u16);
                let (red, green, blue) = layout.decode(pixel);
                let offset = (y * width + x) * 4;
                rgba[offset] = (red >> 8) as u8;
                rgba[offset + 1] = (green >> 8) as u8;
                rgba[offset + 2] = (blue >> 8) as u8;
                rgba[offset + 3] = 0xff;
            }
        }
        Ok(rgba)
    }

    fn map_connection(error: ConnectionError) -> CaptureError {
        CaptureError::Failed(format!("the X11 connection failed: {error}"))
    }

    fn map_reply(error: ReplyError) -> CaptureError {
        match error {
            ReplyError::X11Error(error) => match error.error_kind {
                ErrorKind::Match => CaptureError::Refused,
                ErrorKind::Access => CaptureError::PermissionDenied,
                _ => CaptureError::Failed(format!("the X11 server returned an error: {error:?}")),
            },
            ReplyError::ConnectionError(error) => map_connection(error),
        }
    }

    fn map_id(error: ReplyOrIdError) -> CaptureError {
        CaptureError::Failed(format!("the X11 server refused a resource id: {error}"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use x11rb::protocol::xproto::VisualClass;

        fn image(
            width: u16,
            height: u16,
            depth: u8,
            bits_per_pixel: BitsPerPixel,
            pad: ScanlinePad,
            data: Vec<u8>,
        ) -> Image<'static> {
            Image::new(
                width,
                height,
                pad,
                depth,
                bits_per_pixel,
                ImageOrder::LsbFirst,
                Cow::Owned(data),
            )
            .expect("the test image is well formed")
        }

        fn true_colour(red: u32, green: u32, blue: u32) -> PixelLayout {
            PixelLayout::from_visual_type(Visualtype {
                visual_id: 0x21,
                class: VisualClass::TRUE_COLOR,
                bits_per_rgb_value: 8,
                colormap_entries: 256,
                red_mask: red,
                green_mask: green,
                blue_mask: blue,
            })
            .expect("the test visual is true colour")
        }

        fn monitor(x: i16, y: i16, width: u16, height: u16, primary: bool) -> randr::MonitorInfo {
            randr::MonitorInfo {
                name: 0,
                primary,
                automatic: false,
                x,
                y,
                width,
                height,
                width_in_millimeters: 600,
                height_in_millimeters: 340,
                outputs: Vec::new(),
            }
        }

        fn display(name: &str, primary: bool) -> Display {
            Display {
                id: display_id_for_name(name),
                name: name.to_owned(),
                bounds: Bounds {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
                scale_factor: 1.0,
                primary,
            }
        }

        #[test]
        fn bgrx_becomes_tightly_packed_rgba() {
            // BGRX on a little-endian TrueColor screen: memory is B, G, R, X.
            let data = vec![0x10, 0x20, 0x30, 0x00, 0xaa, 0xbb, 0xcc, 0xff];
            let image = image(2, 1, 24, BitsPerPixel::B32, ScanlinePad::Pad32, data);
            let rgba = rgba_from_image(&image, true_colour(0xff0000, 0xff00, 0xff)).unwrap();
            assert_eq!(
                rgba,
                vec![
                    0x30, 0x20, 0x10, 0xff, // first pixel
                    0xcc, 0xbb, 0xaa, 0xff, // second pixel
                ]
            );
        }

        #[test]
        fn the_fourth_byte_of_a_32_bit_visual_is_not_part_of_the_picture() {
            // The same masks with a 32-bit visual: the fourth byte is the
            // alpha/pad byte and must not leak into RGB or make the frame
            // transparent.
            let data = vec![0x10, 0x20, 0x30, 0x00, 0x10, 0x20, 0x30, 0xff];
            let image = image(2, 1, 32, BitsPerPixel::B32, ScanlinePad::Pad32, data);
            let rgba = rgba_from_image(&image, true_colour(0xff0000, 0xff00, 0xff)).unwrap();
            assert_eq!(
                rgba,
                vec![
                    0x30, 0x20, 0x10, 0xff, // fourth byte 0x00
                    0x30, 0x20, 0x10, 0xff, // fourth byte 0xff
                ]
            );
        }

        #[test]
        fn an_odd_width_reads_each_row_at_its_own_stride() {
            // Three pixels per row, twice: the second row starts at byte 12,
            // not at the middle of a pixel.
            let mut data = Vec::new();
            for index in 0..6u8 {
                data.extend_from_slice(&[
                    index,
                    index.wrapping_add(0x10),
                    index.wrapping_add(0x20),
                    0,
                ]);
            }
            let image = image(3, 2, 24, BitsPerPixel::B32, ScanlinePad::Pad32, data);
            let rgba = rgba_from_image(&image, true_colour(0xff0000, 0xff00, 0xff)).unwrap();

            assert_eq!(rgba.len(), 3 * 2 * 4);
            // The first pixel of the second row.
            assert_eq!(&rgba[12..16], &[0x23, 0x13, 0x03, 0xff]);
            // The last pixel of the second row.
            assert_eq!(&rgba[20..24], &[0x25, 0x15, 0x05, 0xff]);
        }

        #[test]
        fn a_padded_24_bit_row_keeps_its_padding_out_of_the_next_pixel() {
            // Depth 24 with 24 bits per pixel, padded to 32 bits per row:
            // one pixel plus one padding byte per row.
            let data = vec![0x10, 0x20, 0x30, 0xee, 0x40, 0x50, 0x60, 0xee];
            let image = image(1, 2, 24, BitsPerPixel::B24, ScanlinePad::Pad32, data);
            let rgba = rgba_from_image(&image, true_colour(0xff0000, 0xff00, 0xff)).unwrap();
            assert_eq!(rgba, vec![0x30, 0x20, 0x10, 0xff, 0x60, 0x50, 0x40, 0xff]);
        }

        #[test]
        fn the_bottom_right_corner_is_the_last_pixel() {
            let mut data = Vec::new();
            for index in 0..4u8 {
                data.extend_from_slice(&[index, index, index, 0]);
            }
            let image = image(2, 2, 24, BitsPerPixel::B32, ScanlinePad::Pad32, data);
            let rgba = rgba_from_image(&image, true_colour(0xff0000, 0xff00, 0xff)).unwrap();
            assert_eq!(&rgba[12..16], &[3, 3, 3, 0xff]);
        }

        #[test]
        fn a_monitor_maps_to_a_display_with_its_geometry() {
            let monitor = monitor(1920, 0, 2560, 1440, true);
            let display = display_from_monitor("DP-3".into(), &monitor);

            assert_eq!(display.name, "DP-3");
            assert_eq!(display.id, display_id_for_name("DP-3"));
            assert_eq!(
                display.bounds,
                Bounds {
                    x: 1920,
                    y: 0,
                    width: 2560,
                    height: 1440,
                }
            );
            assert_eq!(display.scale_factor, 1.0);
            assert!(display.primary);
        }

        #[test]
        fn exactly_one_display_is_primary() {
            let mut displays = vec![display("HDMI-1", false), display("DP-3", false)];
            normalize_primary(&mut displays);
            assert!(displays[0].primary);
            assert!(!displays[1].primary);

            let mut displays = vec![display("HDMI-1", false), display("DP-3", true)];
            normalize_primary(&mut displays);
            assert!(!displays[0].primary);
            assert!(displays[1].primary);
        }

        #[test]
        fn a_region_is_clamped_to_the_root_window() {
            let root = (1280, 720);
            let region = capture_region(
                &Bounds {
                    x: 1200,
                    y: 700,
                    width: 200,
                    height: 100,
                },
                root,
            )
            .unwrap();
            assert_eq!(
                region,
                Region {
                    x: 1200,
                    y: 700,
                    width: 80,
                    height: 20,
                }
            );

            let region = capture_region(
                &Bounds {
                    x: -50,
                    y: -50,
                    width: 100,
                    height: 100,
                },
                root,
            )
            .unwrap();
            assert_eq!(
                region,
                Region {
                    x: 0,
                    y: 0,
                    width: 50,
                    height: 50,
                }
            );
        }

        #[test]
        fn a_region_outside_the_root_is_an_error_not_a_read() {
            let outside = capture_region(
                &Bounds {
                    x: 2000,
                    y: 0,
                    width: 100,
                    height: 100,
                },
                (1280, 720),
            );
            assert!(matches!(outside, Err(CaptureError::Failed(_))));

            let empty = capture_region(
                &Bounds {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 100,
                },
                (1280, 720),
            );
            assert!(matches!(empty, Err(CaptureError::Failed(_))));
        }

        #[test]
        fn no_display_is_not_supported() {
            assert_eq!(probe_display(None), Err(CaptureError::NotSupported));
            assert_eq!(probe_display(Some("   ")), Err(CaptureError::NotSupported));
        }

        #[test]
        fn enumerating_without_a_display_is_not_supported() {
            assert!(matches!(enumerate(None), Err(CaptureError::NotSupported)));
        }

        #[test]
        fn an_absent_server_is_an_error_not_a_panic() {
            // `/dev/null` is a path, so it is taken as a direct socket path;
            // connecting a Unix socket to it fails immediately. No display is
            // needed and nothing else on the machine affects the result.
            // The exact error variant depends on how the socket attempt
            // fails; the contract is that a server that is not there is an
            // error, not a panic.
            assert!(probe_display(Some("/dev/null")).is_err());
        }

        #[test]
        fn a_display_number_too_large_for_a_tcp_port_is_an_error_not_a_panic() {
            // `x11rb` 0.13 computes `6000 + display` in a `u16`; this used to
            // panic before the guard in `connect`.
            for display in [":59536", ":65534", "localhost:65534"] {
                assert!(
                    probe_display(Some(display)).is_err(),
                    "{display} must not be probed"
                );
            }
            // The largest display number that still fits the port is allowed
            // through to the connect attempt.
            assert!(display_has_a_valid_tcp_port(":59535"));
        }
    }
}
