//! The camera over the document, its pan and zoom, and the players' viewport.

use crate::*;

use pw_core::player_view::{OrientedRect, PlayerCamera, PlayerView};
use pw_core::projection::{Camera, Projection, Viewport};
use pw_core::Point;

/// What a drag of the players' viewport is changing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ViewportGrab {
    /// Move the whole rectangle, keeping its size and angle.
    Move,
    /// Resize from the corner with this index, keeping the opposite corner
    /// still and the frame's shape.
    Resize(usize),
    /// Turn the rectangle about its centre.
    Rotate,
}

/// How close to a quarter turn the grip snaps: within this many degrees the
/// view lands exactly on 0/90/180/270; outside it the angle is free.
pub const ROTATION_DETENT_DEGREES: f32 = 6.0;

/// A drag of the players' viewport, from the press to the release.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ViewportDrag {
    grab: ViewportGrab,
    /// Where the pointer was when the drag began, in map pixels.
    start: Point,
    /// The view before the drag.
    start_view: PlayerView,
    /// The rectangle before the drag, in map pixels.
    start_rect: OrientedRect,
    /// The corner that stays still while resizing, in map pixels.
    anchor: Point,
}

/// Give the rotation a gentle detent around every quarter turn.
///
/// The result is still free: only a value within [`ROTATION_DETENT_DEGREES`]
/// of a quarter is pulled onto it. A drag that lands at 45 degrees stays at
/// 45; one that lands at 88 becomes 90.
pub fn with_rotation_detent(rotation: f32) -> f32 {
    if !rotation.is_finite() {
        return 0.0;
    }
    let normalized = rotation.rem_euclid(360.0);
    let quarter = (normalized / 90.0).round() * 90.0;
    if (normalized - quarter).abs() <= ROTATION_DETENT_DEGREES {
        quarter.rem_euclid(360.0)
    } else {
        normalized
    }
}

/// Whether a map point is inside an oriented rectangle, with a margin in
/// map pixels. The margin grows the hit area around the rectangle's edge.
fn point_in_rect(point: Point, rect: &OrientedRect, margin: f32) -> bool {
    let (sin, cos) = rect.rotation.to_radians().sin_cos();
    let dx = point.x - rect.center.x;
    let dy = point.y - rect.center.y;
    let local_x = cos * dx + sin * dy;
    let local_y = -sin * dx + cos * dy;
    local_x.abs() <= rect.width / 2.0 + margin && local_y.abs() <= rect.height / 2.0 + margin
}

impl App {
    /// The players' camera for a frame of this size.
    ///
    /// The frame's aspect is the window's own, so a player window that moves
    /// to another output or is resized shows more or less of the map at the
    /// same centre and zoom. It never consults the DM's camera.
    pub fn player_camera(&self, width: f32, height: f32) -> PlayerCamera {
        let aspect = if width > 0.0 && height > 0.0 {
            width / height
        } else {
            self.player_aspect
        };
        PlayerCamera::from_view(&self.document.player_view(), self.document.size(), aspect)
    }

    /// The players' frame as the DM's tool draws it on the map.
    ///
    /// This is the `visible_rect` of the players' camera, so it is turned
    /// when the view is turned, and it is a rectangle of the players'
    /// window's shape.
    pub fn player_view_rect(&self) -> OrientedRect {
        let aspect = if self.player_aspect.is_finite() && self.player_aspect > 0.0 {
            self.player_aspect
        } else {
            16.0 / 9.0
        };
        PlayerCamera::from_view(&self.document.player_view(), self.document.size(), aspect)
            .visible_rect()
    }

    /// Store a new players' view and ask for it to be saved.
    ///
    /// The view is document state but not a fog edit: the players see it
    /// immediately (their window reads it on the next frame), so it does not
    /// make the published fog stale by moving the document's revision. It is
    /// saved with the rest of the document.
    pub fn commit_player_view(&mut self, view: PlayerView) {
        if self.document.player_view() == view.clamped() {
            return;
        }
        self.document.set_player_view(view);
        self.note_players_changed();
        self.schedule_save();
    }

    /// Show either the DM view or the players' preview.
    ///
    /// The segmented control names one of the two views, so a press on it is
    /// idempotent: asking for the view already showing changes nothing, and
    /// asking for the other one switches immediately. The keyboard's toggle
    /// is built on top rather than the switch reading its own result.
    pub fn set_player_view(&mut self, preview: bool) {
        self.player_view = preview;
    }

    /// Switch the DM's own window between the DM view and the players'
    /// preview.
    pub fn toggle_player_view(&mut self) {
        self.set_player_view(!self.player_view);
    }

    /// Record what the shell actually did with the players' window.
    ///
    /// This is a report, not a request: the shell calls it when the window
    /// handle changes, and [`App::is_sharing`] reads the reported liveness.
    pub fn set_sharing(&mut self, sharing: bool, notice: Option<String>) {
        self.player_window = sharing;
        self.share.observe(sharing, self.share.cast_alive);
        self.share_notice = notice;
    }

    /// Whether the players' window exists or the casting child is alive.
    ///
    /// Exact, because it reads the two liveness reports rather than a flag
    /// someone set when they asked. A window or process that dies on its own
    /// makes this false without anyone pressing Stop.
    pub fn is_sharing(&self) -> bool {
        self.share.is_sharing()
    }

    /// The point a rotation handle sits at, in map pixels.
    ///
    /// It is beyond the top edge of the frame, along the frame's own up
    /// direction, so it turns with the rectangle.
    pub fn viewport_rotation_handle(&self) -> Point {
        let rect = self.player_view_rect();
        let (sin, cos) = rect.rotation.to_radians().sin_cos();
        let top = Point::new(
            rect.center.x + sin * rect.height / 2.0,
            rect.center.y - cos * rect.height / 2.0,
        );
        let gap = (rect.height * 0.08).max(1.0);
        Point::new(top.x + sin * gap, top.y - cos * gap)
    }

    /// Begin a drag of the players' viewport at a map point.
    ///
    /// `tolerance` is how close the pointer has to be to a corner or the
    /// rotation handle, in map pixels; the shell converts its screen
    /// tolerance through its own zoom so the handles feel the same at every
    /// zoom. Returns whether the press was taken; a press elsewhere is not,
    /// so the map below is not edited by a miss.
    pub fn begin_viewport_drag(&mut self, point: Point, tolerance: f32) -> bool {
        let rect = self.player_view_rect();
        let corners = rect.corners();
        let tolerance = tolerance.max(0.5);
        let mut nearest = None;
        for (index, corner) in corners.iter().enumerate() {
            let distance = ((corner.x - point.x).powi(2) + (corner.y - point.y).powi(2)).sqrt();
            if distance <= tolerance && nearest.is_none_or(|(_, best)| distance < best) {
                nearest = Some((index, distance));
            }
        }
        let grab = if let Some((index, _)) = nearest {
            ViewportGrab::Resize(index)
        } else {
            let handle = self.viewport_rotation_handle();
            let distance = ((handle.x - point.x).powi(2) + (handle.y - point.y).powi(2)).sqrt();
            if distance <= tolerance * 1.6 {
                ViewportGrab::Rotate
            } else if point_in_rect(point, &rect, 0.0) {
                ViewportGrab::Move
            } else {
                return false;
            }
        };
        let anchor = match grab {
            ViewportGrab::Resize(index) => corners[(index + 2) % 4],
            _ => rect.center,
        };
        self.viewport_drag = Some(ViewportDrag {
            grab,
            start: point,
            start_view: self.document.player_view(),
            start_rect: rect,
            anchor,
        });
        true
    }

    /// Continue a viewport drag to a map point.
    pub fn update_viewport_drag(&mut self, point: Point) {
        let Some(drag) = self.viewport_drag else {
            return;
        };
        let map_size = self.document.size();
        let aspect = self.player_aspect;
        let view = match drag.grab {
            ViewportGrab::Move => drag.start_view.with_center(Point::new(
                drag.start_view.center.x + (point.x - drag.start.x),
                drag.start_view.center.y + (point.y - drag.start.y),
            )),
            ViewportGrab::Rotate => {
                let start_angle = (drag.start.y - drag.start_rect.center.y)
                    .atan2(drag.start.x - drag.start_rect.center.x);
                let now_angle =
                    (point.y - drag.start_rect.center.y).atan2(point.x - drag.start_rect.center.x);
                let delta = (now_angle - start_angle).to_degrees();
                // The rectangle turns with the handle; the stored view
                // turns the other way, because the map turns on screen. A
                // quarter turn has a soft detent a few degrees wide; any
                // other angle is free.
                drag.start_view
                    .with_rotation(with_rotation_detent(drag.start_view.rotation - delta))
            }
            ViewportGrab::Resize(index) => {
                let (sin, cos) = drag.start_rect.rotation.to_radians().sin_cos();
                let dx = point.x - drag.anchor.x;
                let dy = point.y - drag.anchor.y;
                let local_x = cos * dx + sin * dy;
                let local_y = -sin * dx + cos * dy;
                let sign = |index: usize| match index {
                    0 => (-1.0, -1.0),
                    1 => (1.0, -1.0),
                    2 => (1.0, 1.0),
                    _ => (-1.0, 1.0),
                };
                let (sx, sy) = sign(index);
                let width = local_x.abs().max(local_y.abs() * aspect).max(1.0);
                let height = (width / aspect).max(1.0);
                let half_w = sx * width / 2.0;
                let half_h = sy * height / 2.0;
                let center = Point::new(
                    drag.anchor.x + cos * half_w - sin * half_h,
                    drag.anchor.y + sin * half_w + cos * half_h,
                );
                PlayerView::for_rect(
                    &OrientedRect {
                        center,
                        width,
                        height,
                        rotation: drag.start_rect.rotation,
                    },
                    map_size,
                    aspect,
                )
            }
        };
        self.commit_player_view(view);
    }

    /// End a viewport drag, keeping the view where the pointer left it.
    pub fn end_viewport_drag(&mut self) {
        self.viewport_drag = None;
    }

    /// Whether a viewport drag is in progress.
    pub fn dragging_viewport(&self) -> bool {
        self.viewport_drag.is_some()
    }
}

impl App {
    /// Move the camera, kept over the map.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let (width, height) = self.document.size();
        self.camera.center.x = (self.camera.center.x + dx).clamp(0.0, width);
        self.camera.center.y = (self.camera.center.y + dy).clamp(0.0, height);
    }

    /// Pan the map by a movement of the pointer on the screen.
    ///
    /// The camera's centre moves in **map** pixels, so a screen pixel is
    /// worth `1 / zoom` map pixels. The sign is the opposite of [`App::pan`]:
    /// `pan` moves the *view* right, while a drag has to keep the map point
    /// under the pointer, which moves the *content* right and therefore the
    /// camera left. That is what makes the map follow the pointer exactly.
    pub fn pan_by_screen(&mut self, dx: f32, dy: f32) {
        let zoom = self.camera.zoom;
        if zoom <= 0.0 {
            return;
        }
        self.pan(-dx / zoom, -dy / zoom);
    }

    /// Where a map point is on the DM window's screen, in pixels.
    ///
    /// The pointer arrives as a map point, but a drag's movement has to be
    /// measured on the screen: the map point under the pointer changes as
    /// the camera moves. This is the same projection the shell maps the
    /// pointer through.
    pub(crate) fn screen_position(&self, point: Point) -> Point {
        let (width, height) = self.view_size();
        view_projection(&self.camera, width, height, 1.0).map_to_screen(point)
    }

    /// Zoom the camera, kept within sane bounds.
    pub fn zoom(&mut self, factor: f32) {
        self.camera.zoom = (self.camera.zoom * factor).clamp(0.02, 16.0);
    }
}

impl App {
    /// The DM window's size, as the shell last reported it.
    pub(crate) fn view_size(&self) -> (u32, u32) {
        (self.view_width, self.view_height)
    }
}

/// The projection over the document, for a viewport of this size.
///
/// The GPUI window builds every frame through this one function, so the
/// pointer maps to the map with the same projection the draw list uses.
pub fn view_projection(camera: &Camera, width: u32, height: u32, ratio: f32) -> Projection {
    Projection::new(
        *camera,
        Viewport {
            width: width as f32,
            height: height as f32,
            device_pixel_ratio: ratio,
        },
    )
}

/// The projection a players' camera becomes for a frame of this size.
///
/// `PlayerCamera` carries the visible map span and the rotation; a
/// `Projection` carries a zoom in screen pixels per map pixel and the same
/// rotation. The zoom follows from the frame's width and the camera's span,
/// which is what makes a window resize show more of the map instead of
/// zooming it.
pub fn player_projection(camera: &PlayerCamera, width: f32, height: f32, ratio: f32) -> Projection {
    let zoom = if camera.width.is_finite() && camera.width > 0.0 {
        width / camera.width
    } else {
        1.0
    };
    Projection::new(
        Camera {
            center: camera.center,
            zoom,
        },
        Viewport {
            width,
            height,
            device_pixel_ratio: ratio,
        },
    )
    .with_rotation(camera.rotation)
}
impl App {
    /// Fit the whole map into the window.
    pub fn fit_to_window(&mut self) {
        let (map_width, map_height) = self.document.size();
        let (width, height) = (self.view_width as f32, self.view_height as f32);
        self.camera.zoom = self.fit_zoom(width, height);
        self.camera.center = Point::new(map_width / 2.0, map_height / 2.0);
    }

    /// The zoom that shows the whole map in a viewport of this size.
    ///
    /// It fills the viewport rather than stopping at 1:1: a projector shows
    /// a map to a room, and a map at its own pixel size in the middle of a
    /// large screen is too small to read.
    pub fn fit_zoom(&self, width: f32, height: f32) -> f32 {
        let (map_width, map_height) = self.document.size();
        ((width / map_width).min(height / map_height) * 0.98).clamp(0.02, 16.0)
    }
}
