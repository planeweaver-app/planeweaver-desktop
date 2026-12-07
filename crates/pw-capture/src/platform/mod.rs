//! Platform capture backends.
//!
//! Each backend follows the same shape: [`probe`] reports honestly whether it
//! can work here, [`displays`] enumerates the screens, and [`capture`] grabs a
//! frame. The APIs each backend uses are named in its module documentation.

pub mod macos;
pub mod wayland_ext;

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) mod pipewire_capture;
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) mod wayland_outputs;

#[cfg(all(unix, not(target_os = "macos")))]
pub mod wayland_portal;
#[cfg(all(unix, not(target_os = "macos")))]
pub mod wayland_wlr;
pub mod windows;
pub mod x11;

/// The display identifier for a connector or monitor name.
///
/// A hash rather than the enumeration index: the DM's chosen projector must
/// survive a reordering or a monitor being unplugged and replugged. FNV-1a is
/// used because it is tiny, deterministic and has no dependency. Wayland
/// connector names and X11 RandR monitor names therefore hash into the same
/// space, so the identity is stable whichever backend enumerates.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn display_id_for_name(name: &str) -> crate::DisplayId {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    crate::DisplayId(hash)
}
