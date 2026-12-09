//! The pipeline, without a television.
//!
//! These tests cover the three rules the tool cannot get wrong:
//!
//! * the players get the **published** snapshot, not the DM's working fog;
//! * a static map sends **one** frame and then only the keepalive cadence,
//!   because a Cast receiver kills a stream whose clock stops;
//! * a save that only moved the working fog sends nothing, and a publish
//!   sends exactly one frame.
//!
//! The renderer is exercised for real on this machine's GPU when it has one;
//! on a machine without an adapter those two tests are skipped with a note
//! rather than passing silently.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use planeweaver_cast::frame::{FrameProducer, GpuProducer, SolidProducer};
use planeweaver_cast::pump::{Pump, Tick};
use planeweaver_cast::sink::MemorySink;
use planeweaver_cast::source::Source;
use pw_core::grid::{Cell, GridSpec};
use pw_core::hlc::Hlc;
use pw_core::map::{AssetRef, Layer, LayerKind, MapDocument};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A temporary map and its session file.
struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(color: image::Rgba<u8>) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "planeweaver-cast-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).expect("a temporary directory");
        image::RgbaImage::from_pixel(64, 64, color)
            .save(dir.join("map.png"))
            .expect("a map PNG");
        Self { dir }
    }

    fn map(&self) -> PathBuf {
        self.dir.join("map.png")
    }

    fn session(&self) -> PathBuf {
        self.dir.join("map.png.planeweaver.json")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn at() -> Hlc {
    Hlc::new(1, 0, [0; 16])
}

/// A map document with the map layer, ready to have fog painted on it.
fn document() -> MapDocument {
    let mut document = MapDocument::new("test", GridSpec::new(70, 64, 64));
    document.layers.push(Layer::new(
        uuid::Uuid::new_v4(),
        "map",
        LayerKind::MapImage {
            asset: AssetRef::new("map"),
        },
    ));
    document
}

fn write_session(path: &Path, document: &MapDocument) {
    std::fs::write(path, pw_store::serialize_map(document).unwrap()).expect("a session file");
}

/// A pump that sends only a change or a forced frame, for the tests whose
/// subject is *which* picture is sent rather than the cadence.
fn changes_only() -> Pump {
    Pump::with_keepalive(Duration::MAX)
}

fn visible(source: &Source, cell: Cell) -> bool {
    source
        .document
        .fog
        .state(cell)
        .is_some_and(|state| state.is_visible())
}

#[test]
fn a_static_map_sends_one_frame_and_a_publish_sends_one_more() {
    let fixture = Fixture::new(image::Rgba([200, 0, 0, 255]));
    let mut document = document();
    document.fog.reveal(Cell::new(1, 1), at());
    document.publish_fog();
    document.touch(at());
    write_session(&fixture.session(), &document);

    let (mut source, notes) =
        Source::load(&fixture.map(), Some(&fixture.session()), 70).expect("the fixture loads");
    assert!(
        notes.iter().any(|note| note.contains("64x64 px")),
        "the load should say what it read: {notes:?}"
    );
    assert_eq!(source.revealed_cells(), 1);

    let mut pump = changes_only();
    let mut producer = SolidProducer::new(64, 36, [1, 2, 3, 255]);
    let mut sink = MemorySink::new();

    // The first frame goes even though the file has not moved since the load.
    assert!(matches!(
        pump.tick(Duration::ZERO, &mut source, &mut producer, &mut sink),
        Ok(Tick::Sent { .. })
    ));
    assert_eq!(sink.frames(), 1);
    assert_eq!(producer.renders(), 1);

    // A static map: nothing is rendered and nothing is sent.
    for tick in 1..=3 {
        assert!(matches!(
            pump.tick(
                Duration::from_millis(250 * tick),
                &mut source,
                &mut producer,
                &mut sink
            ),
            Ok(Tick::Idle)
        ));
    }
    assert_eq!(sink.frames(), 1);
    assert_eq!(producer.renders(), 1, "an unchanged map must not re-render");

    // A save in the middle of a stroke: the working fog moved, the published
    // snapshot did not. The players must not see it.
    document.fog.reveal(Cell::new(20, 20), at());
    document.touch(at());
    write_session(&fixture.session(), &document);
    assert!(
        matches!(
            pump.tick(
                Duration::from_secs(1),
                &mut source,
                &mut producer,
                &mut sink
            ),
            Ok(Tick::Idle)
        ),
        "a save that did not publish must send nothing"
    );
    assert_eq!(sink.frames(), 1);
    assert!(!visible(&source, Cell::new(20, 20)));

    // Publish: that is the DM's decision to show it, and it is one frame.
    document.publish_fog();
    document.touch(at());
    write_session(&fixture.session(), &document);
    assert!(matches!(
        pump.tick(
            Duration::from_millis(1500),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Sent { .. })
    ));
    assert_eq!(sink.frames(), 2);
    assert_eq!(producer.renders(), 2);
    assert!(visible(&source, Cell::new(20, 20)));

    // And quiet again.
    assert!(matches!(
        pump.tick(
            Duration::from_millis(1750),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Idle)
    ));
    assert_eq!(sink.frames(), 2);
}

#[test]
fn a_static_map_is_kept_alive_at_the_keepalive_cadence() {
    // This is the bug the receiver showed: one frame and then silence made
    // its `MEDIA_STATUS.currentTime` stay at 0 until the mirroring app
    // disappeared. The default pump must keep sending.
    let fixture = Fixture::new(image::Rgba([5, 5, 5, 255]));
    let mut document = document();
    document.fog.reveal(Cell::new(1, 1), at());
    document.publish_fog();
    document.touch(at());
    write_session(&fixture.session(), &document);

    let (mut source, _) =
        Source::load(&fixture.map(), Some(&fixture.session()), 70).expect("the fixture loads");
    let mut pump = Pump::with_keepalive(Duration::from_millis(500));
    let mut producer = SolidProducer::new(64, 36, [1, 2, 3, 255]);
    let mut sink = MemorySink::new();

    let first = pump
        .tick(Duration::ZERO, &mut source, &mut producer, &mut sink)
        .expect("the first frame");
    assert!(matches!(
        first,
        Tick::Sent {
            keepalive: false,
            ..
        }
    ));
    assert_eq!(sink.frames(), 1);

    // Too soon: nothing.
    assert!(matches!(
        pump.tick(
            Duration::from_millis(250),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Idle)
    ));
    assert_eq!(sink.frames(), 1);

    // The cadence is due, and it says so.
    assert!(matches!(
        pump.tick(
            Duration::from_millis(500),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Sent {
            keepalive: true,
            ..
        })
    ));
    assert_eq!(sink.frames(), 2);
    assert_eq!(pump.keepalive_frames(), 1);

    // A publish does not wait for the cadence; the next frame is a change,
    // not a keepalive, and the cadence restarts from it.
    document.fog.reveal(Cell::new(2, 1), at());
    document.publish_fog();
    document.touch(at());
    write_session(&fixture.session(), &document);
    assert!(matches!(
        pump.tick(
            Duration::from_millis(600),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Sent {
            keepalive: false,
            ..
        })
    ));
    assert_eq!(sink.frames(), 3);
    assert_eq!(pump.keepalive_frames(), 1);

    assert!(matches!(
        pump.tick(
            Duration::from_millis(1000),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Idle)
    ));
    assert!(matches!(
        pump.tick(
            Duration::from_millis(1100),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Sent {
            keepalive: true,
            ..
        })
    ));
    assert_eq!(pump.keepalive_frames(), 2);
}

#[test]
fn a_half_written_save_is_skipped_and_the_next_good_save_is_read() {
    let fixture = Fixture::new(image::Rgba([0, 0, 200, 255]));
    let mut document = document();
    document.fog.reveal(Cell::new(1, 1), at());
    document.publish_fog();
    write_session(&fixture.session(), &document);
    let good = std::fs::read(fixture.session()).unwrap();

    let (mut source, _) = Source::load(&fixture.map(), Some(&fixture.session()), 70).unwrap();
    let mut pump = changes_only();
    let mut producer = SolidProducer::new(32, 18, [0, 0, 0, 255]);
    let mut sink = MemorySink::new();
    assert!(matches!(
        pump.tick(Duration::ZERO, &mut source, &mut producer, &mut sink),
        Ok(Tick::Sent { .. })
    ));

    // The writer is in the middle of truncating and writing.
    std::fs::write(fixture.session(), &good[..good.len() / 2]).unwrap();
    assert!(matches!(
        pump.tick(
            Duration::from_millis(250),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Stale(_))
    ));
    assert_eq!(sink.frames(), 1, "a broken save must not cost a frame");

    // The save completed, and it holds the same picture.
    std::fs::write(fixture.session(), &good).unwrap();
    assert!(matches!(
        pump.tick(
            Duration::from_millis(500),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Idle)
    ));
    assert_eq!(sink.frames(), 1);

    // A later publish is read normally.
    document.fog.reveal(Cell::new(40, 40), at());
    document.publish_fog();
    document.touch(at());
    write_session(&fixture.session(), &document);
    assert!(matches!(
        pump.tick(
            Duration::from_secs(1),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Sent { .. })
    ));
    assert_eq!(sink.frames(), 2);
}

#[test]
fn the_working_fog_never_reaches_the_players() {
    let fixture = Fixture::new(image::Rgba([10, 200, 10, 255]));
    let mut document = document();
    document.fog.reveal(Cell::new(1, 1), at());
    document.publish_fog();
    // A stroke after the publish, not published.
    document.fog.reveal(Cell::new(30, 30), at());
    document.touch(at());
    write_session(&fixture.session(), &document);

    let (source, _) = Source::load(&fixture.map(), Some(&fixture.session()), 70).unwrap();
    assert!(visible(&source, Cell::new(1, 1)));
    assert!(
        !visible(&source, Cell::new(30, 30)),
        "the players' grid must hold the published snapshot, not the working fog"
    );
}

#[test]
fn the_renderer_draws_the_player_view_headless() {
    // No session: the map is fully shrouded, so the players' frame must be
    // black even though the map image is bright red. That is the opaque fog,
    // not a stylistic choice.
    let fixture = Fixture::new(image::Rgba([255, 0, 0, 255]));
    let (mut source, _) = Source::load(&fixture.map(), None, 70).unwrap();
    let mut producer =
        match GpuProducer::new(64, 36, source.map.clone(), source.map_directory.clone()) {
            Ok(producer) => producer,
            Err(error) => {
                eprintln!("skipping the headless render: no GPU adapter ({error})");
                return;
            }
        };
    let frame = producer.frame(&mut source.document).expect("a frame");
    assert_eq!(frame.len(), 64 * 36 * 4);
    let centre = pixel(&frame, 64, 32, 18);
    assert_eq!(
        centre,
        [0, 0, 0, 255],
        "a fully shrouded players' view must be opaque black, not the map"
    );

    // A published, fully revealed fog lets the map through.
    let mut document = document();
    document.fog.reveal_all(at());
    document.publish_fog();
    document.touch(at());
    write_session(&fixture.session(), &document);
    let (mut source, _) = Source::load(&fixture.map(), Some(&fixture.session()), 70).unwrap();
    let mut producer =
        match GpuProducer::new(64, 36, source.map.clone(), source.map_directory.clone()) {
            Ok(producer) => producer,
            Err(error) => {
                eprintln!("skipping the headless render: no GPU adapter ({error})");
                return;
            }
        };
    let frame = producer.frame(&mut source.document).expect("a frame");
    let centre = pixel(&frame, 64, 32, 18);
    assert!(
        centre[0] > 150 && centre[1] < 60 && centre[2] < 60 && centre[3] == 255,
        "a revealed map must show through: got {centre:?}"
    );
}

#[test]
fn a_dump_is_a_png_of_the_frame() {
    let fixture = Fixture::new(image::Rgba([1, 2, 3, 255]));
    let path = fixture.dir.join("frame.png");
    let pixels = vec![40u8; 4 * 3 * 4];
    planeweaver_cast::frame::write_png(&path, 4, 3, &pixels).expect("a PNG");
    let image = image::open(&path).expect("a readable PNG").to_rgba8();
    assert_eq!(image.dimensions(), (4, 3));
    assert_eq!(image.get_pixel(0, 0).0, [40, 40, 40, 40]);
}

fn pixel(frame: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * width + x) * 4) as usize;
    [
        frame[start],
        frame[start + 1],
        frame[start + 2],
        frame[start + 3],
    ]
}

#[test]
fn a_corrupt_session_starts_shrouded_instead_of_refusing_to_cast() {
    let fixture = Fixture::new(image::Rgba([0, 255, 0, 255]));
    std::fs::write(fixture.session(), b"{ this is not a document").unwrap();

    let (mut source, notes) = Source::load(&fixture.map(), Some(&fixture.session()), 70)
        .expect("a corrupt session must not stop the cast");
    assert!(
        notes
            .iter()
            .any(|note| note.contains("starting fully shrouded")),
        "the failure should be named: {notes:?}"
    );
    assert_eq!(source.revealed_cells(), 0);

    // And the pipeline still works: the players get a fully shrouded frame.
    let mut pump = changes_only();
    let mut producer = SolidProducer::new(16, 9, [0, 0, 0, 255]);
    let mut sink = MemorySink::new();
    assert!(matches!(
        pump.tick(Duration::ZERO, &mut source, &mut producer, &mut sink),
        Ok(Tick::Sent { .. })
    ));
    assert_eq!(sink.frames(), 1);
}

#[test]
fn a_session_without_a_published_snapshot_publishes_its_working_fog() {
    let fixture = Fixture::new(image::Rgba([0, 0, 255, 255]));
    let mut document = document();
    document.fog.reveal(Cell::new(2, 2), at());
    // Older sessions have no `published_fog`; the app publishes the working
    // fog at startup, and this tool applies the same rule, saying so.
    document.touch(at());
    write_session(&fixture.session(), &document);

    let (source, notes) = Source::load(&fixture.map(), Some(&fixture.session()), 70).unwrap();
    assert!(
        notes
            .iter()
            .any(|note| note.contains("no published snapshot")),
        "the fallback should be named: {notes:?}"
    );
    assert!(visible(&source, Cell::new(2, 2)));
}

#[test]
fn a_dragged_token_is_not_shown_until_it_is_published() {
    use pw_core::token::{Token, TokenSize};

    let fixture = Fixture::new(image::Rgba([120, 120, 120, 255]));
    let mut document = document();
    let mut token = Token::new(
        uuid::Uuid::new_v4(),
        pw_core::Point::new(10.0, 10.0),
        TokenSize::from_cells(20.0),
    );
    token.label = "Aria".to_string();
    token.visible_to_players = true;
    document.tokens.push(token);
    document.fog.reveal(Cell::new(1, 1), at());
    document.publish_fog();
    document.touch(at());
    write_session(&fixture.session(), &document);

    let (mut source, _) = Source::load(&fixture.map(), Some(&fixture.session()), 70).unwrap();
    let mut pump = changes_only();
    let mut producer = SolidProducer::new(64, 36, [0, 0, 0, 255]);
    let mut sink = MemorySink::new();
    assert!(matches!(
        pump.tick(Duration::ZERO, &mut source, &mut producer, &mut sink),
        Ok(Tick::Sent { .. })
    ));
    assert_eq!(source.document.tokens[0].position.x, 10.0);

    // The desktop application saves a dragged token without publishing it;
    // its player window does not move the token until the next publish. The
    // cast must not move it either.
    document.tokens[0].position = pw_core::Point::new(200.0, 200.0);
    document.touch(at());
    write_session(&fixture.session(), &document);
    assert!(
        matches!(
            pump.tick(
                Duration::from_millis(250),
                &mut source,
                &mut producer,
                &mut sink
            ),
            Ok(Tick::Idle)
        ),
        "an unpublished token move must send nothing"
    );
    assert_eq!(source.document.tokens[0].position.x, 10.0);

    // Publishing makes it the published token list, and it is one frame.
    document.publish_fog();
    write_session(&fixture.session(), &document);
    assert!(matches!(
        pump.tick(
            Duration::from_millis(500),
            &mut source,
            &mut producer,
            &mut sink
        ),
        Ok(Tick::Sent { .. })
    ));
    assert_eq!(source.document.tokens[0].position.x, 200.0);
}
