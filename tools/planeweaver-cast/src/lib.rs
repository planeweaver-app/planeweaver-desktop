//! The players' view of a Planeweaver map, streamed to a Cast receiver.
//!
//! # What this is
//!
//! `planeweaver-cast` is a headless projector: it loads a map and the session
//! file beside it, renders the **player** view - the published fog, opaque - on
//! a GPU with no window, and pushes the frames into a Cast Streaming session
//! with [`tvpipe`], so a table needs no HDMI cable.
//!
//! The parts, in the order the picture flows through them:
//!
//! | module | job |
//! |---|---|
//! | [`cli`] | the flags, and what a session actually uses (even sizes, a sane rate) |
//! | [`receiver`] | choosing a receiver: by address, or by a name discovery found |
//! | [`mdns`] | the mDNS browse from port 5353, because receivers ignore legacy-unicast queries |
//! | [`source`] | the map and its session; **the published fog**, never the working one |
//! | [`frame`] | the headless renderer and the player view |
//! | [`sink`] | `tvpipe`: connect, write a frame, report stats, tear down |
//! | [`pump`] | the rule: changes at once, and a slow keepalive so a live receiver never goes silent |
//!
//! # The two rules that are not this crate's to change
//!
//! The fog's opacity is decided by `pw_viewer`: the player view draws it
//! opaque, because a translucent fog in the player view leaks the map. This
//! crate only ever builds the player view, so it cannot get that wrong.
//!
//! The published snapshot is what the players see. The application keeps one
//! working fog and publishes a snapshot of it; this crate materialises that
//! snapshot with `FogGrid::from_published` and never draws the working fog.
//!
//! # Why this is a separate workspace
//!
//! `tvpipe` is pinned to the exact version the ADR verified, and the main
//! workspace must not grow a dependency on it in its own lockfile. This crate
//! therefore has its own `[workspace]` and `Cargo.lock`, exactly like
//! `tools/cast-matrix`, and depends on the production crates by path.

pub mod cli;
pub mod frame;
pub mod mdns;
pub mod pump;
pub mod receiver;
pub mod sink;
pub mod source;
