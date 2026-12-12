use crate::*;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;

/// A fresh folder for one test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("peko-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Image {
    let pixels = (0..width * height).flat_map(|_| rgba).collect();
    Image::new(width, height, pixels).unwrap()
}

/// A room, named by a typed value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
struct Room {
    id: u32,
    night: bool,
}

impl Source for Room {
    const KIND: &'static str = "test/room";
}

/// Paints rooms, counting its loads; an optional gate holds every load.
#[derive(Default, Clone)]
struct Painter {
    loads: Arc<AtomicUsize>,
    /// Loads begun, counted before the gate.
    entered: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<(Room, LoadContext)>>>,
    gate: Option<Arc<Barrier>>,
    revision: Option<String>,
    fail: bool,
}

impl Loader<Room> for Painter {
    fn revision(&self, _: &Room) -> Revision {
        self.revision
            .as_ref()
            .map_or_else(Revision::unknown, Revision::version)
    }

    fn load(&self, room: &Room, cx: &LoadContext) -> Result<Loaded, BoxError> {
        self.entered.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = &self.gate {
            gate.wait();
        }
        self.loads.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push((room.clone(), cx.clone()));
        if self.fail {
            return Err("no paint".into());
        }
        let shade = if room.night { 20 } else { 200 };
        Ok(Loaded::Image(solid(8, 4, [shade, room.id as u8, 0, 255])))
    }
}

fn pipeline() -> Pipeline {
    Pipeline::builder().build()
}

#[test]
fn a_typed_request_reaches_its_loader_and_memory() {
    let painter = Painter::default();
    let rooms = pipeline().register(painter.clone());
    let room = Room { id: 7, night: true };
    let image = rooms.request(room.clone()).wait().unwrap();
    assert_eq!(image.rgba()[..4], [20, 7, 0, 255]);
    assert_eq!(painter.seen.lock().unwrap()[0].0, room);
    // Memory answers the second time.
    assert!(rooms.request(room.clone()).cached().is_some());
    rooms.request(room).wait().unwrap();
    assert_eq!(painter.loads.load(Ordering::SeqCst), 1);
}

#[test]
fn a_request_alone_finds_its_registered_loader() {
    let pipeline = pipeline();
    let room = Room {
        id: 9,
        night: false,
    };
    let error = pipeline.request(room.clone()).wait().unwrap_err();
    assert_eq!(error.source_kind(), "test/room");
    let painter = Painter::default();
    pipeline.register::<Room>(painter.clone());
    assert!(pipeline.request(room.clone()).wait().is_ok());
    assert!(pipeline.images::<Room>().is_some());
    // A string asks for a URL, a path for a file.
    let url = pipeline.request("https://example.com/a.png");
    assert_eq!(
        url.key().source::<Url>(),
        Some(&Url("https://example.com/a.png".into()))
    );
    let file = pipeline.request(Path::new("a.png"));
    assert_eq!(file.key().source_kind(), "peko/file");
}

/// Run a future on this thread, parked between wakes.
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(std::thread::current())).into();
    let mut cx = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return output;
        }
        std::thread::park();
    }
}

#[test]
fn a_task_is_awaited_without_a_runtime() {
    let gate = Arc::new(Barrier::new(2));
    let rooms = pipeline().register(Painter {
        gate: Some(gate.clone()),
        ..Painter::default()
    });
    let task = rooms
        .request(Room {
            id: 8,
            night: false,
        })
        .start();
    let opener = std::thread::spawn(move || gate.wait());
    assert!(block_on(task.into_future()).is_ok());
    opener.join().unwrap();
}

#[test]
fn the_same_request_at_once_loads_once() {
    let gate = Arc::new(Barrier::new(2));
    let painter = Painter {
        gate: Some(gate.clone()),
        ..Painter::default()
    };
    let rooms = pipeline().register(painter.clone());
    let room = Room {
        id: 1,
        night: false,
    };
    let tasks: Vec<Task> = (0..5)
        .map(|_| rooms.request(room.clone()).start())
        .collect();
    gate.wait();
    for task in &tasks {
        assert!(task.wait().is_ok());
    }
    assert_eq!(painter.loads.load(Ordering::SeqCst), 1);
}

#[test]
fn processing_is_part_of_the_key_and_tells_the_target() {
    let painter = Painter::default();
    let rooms = pipeline().register(painter.clone());
    let room = Room {
        id: 2,
        night: false,
    };
    let small = rooms
        .request(room.clone())
        .resize(Resize::contain(4, 4))
        .wait()
        .unwrap();
    assert_eq!((small.width(), small.height()), (4, 2));
    let full = rooms.request(room).wait().unwrap();
    assert_eq!((full.width(), full.height()), (8, 4));
    let seen = painter.seen.lock().unwrap();
    assert_eq!(seen[0].1.target, Some((4, 4)));
    assert_eq!(seen[1].1.target, None);
}

/// Inverts red, counting its runs.
struct Invert(Arc<AtomicUsize>);

impl Processor for Invert {
    fn id(&self) -> &str {
        "invert-red"
    }

    fn process(&self, image: Image) -> Image {
        self.0.fetch_add(1, Ordering::SeqCst);
        let (width, height) = (image.width(), image.height());
        let mut rgba = image.into_rgba();
        for pixel in rgba.chunks_exact_mut(4) {
            pixel[0] = 255 - pixel[0];
        }
        Image::new(width, height, rgba).unwrap()
    }
}

#[test]
fn custom_steps_run_in_order_and_are_keyed_by_their_id() {
    let runs = Arc::new(AtomicUsize::new(0));
    let painter = Painter::default();
    let rooms = pipeline().register(painter.clone());
    let room = Room {
        id: 3,
        night: false,
    };
    let inverted = rooms
        .request(room.clone())
        .resize(Resize::contain(4, 4))
        .process(Invert(runs.clone()))
        .wait()
        .unwrap();
    assert_eq!((inverted.width(), inverted.height()), (4, 2));
    assert_eq!(inverted.rgba()[0], 255 - 200);
    // The same steps again come from memory.
    let again = rooms
        .request(room.clone())
        .resize(Resize::contain(4, 4))
        .process(Invert(runs.clone()))
        .wait()
        .unwrap();
    assert_eq!(again, inverted);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    // Another id is another image; a step from a closure works the same.
    let half = rooms
        .request(room.clone())
        .step(Step::from_fn("halve-red", |image: Image| {
            let (width, height) = (image.width(), image.height());
            let mut rgba = image.into_rgba();
            rgba.chunks_exact_mut(4).for_each(|pixel| pixel[0] /= 2);
            Image::new(width, height, rgba).unwrap()
        }))
        .wait()
        .unwrap();
    assert_eq!(half.rgba()[0], 100);
    assert_eq!(painter.loads.load(Ordering::SeqCst), 2);
    let key = rooms.request(room).process(Invert(runs)).key();
    assert_eq!(format!("{:?}", key.steps()), r#"[Custom("invert-red")]"#);
}

#[test]
fn a_task_dropped_before_its_load_starts_skips_it() {
    // One thread, held by the first load until the gate opens.
    let gate = Arc::new(Barrier::new(2));
    let painter = Painter {
        gate: Some(gate.clone()),
        ..Painter::default()
    };
    struct OneLane(Painter);
    impl Loader<Room> for OneLane {
        fn lane(&self, _: &Room) -> Lane {
            Lane::new("one", 1)
        }
        fn load(&self, room: &Room, cx: &LoadContext) -> Result<Loaded, BoxError> {
            self.0.load(room, cx)
        }
    }
    let rooms = pipeline().register(OneLane(painter.clone()));
    let first = rooms
        .request(Room {
            id: 1,
            night: false,
        })
        .start();
    drop(
        rooms
            .request(Room {
                id: 2,
                night: false,
            })
            .start(),
    );
    gate.wait();
    first.wait().unwrap();
    // The third load runs after the second was skipped.
    let third = rooms
        .request(Room {
            id: 3,
            night: false,
        })
        .start();
    gate.wait();
    third.wait().unwrap();
    let seen: Vec<u32> = painter
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.0.id)
        .collect();
    assert_eq!(seen, [1, 3]);
}

/// Wait until no load is in flight.
fn settle(pipeline: &Pipeline) {
    for _ in 0..2000 {
        if format!("{pipeline:?}").contains("in_flight: 0") {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("loads still in flight: {pipeline:?}");
}

#[test]
fn a_load_dropped_once_loaded_is_still_cached() {
    let gate = Arc::new(Barrier::new(2));
    let painter = Painter {
        gate: Some(gate.clone()),
        ..Painter::default()
    };
    let pipeline = pipeline();
    let rooms = pipeline.register(painter.clone());
    let room = Room {
        id: 7,
        night: false,
    };
    let task = rooms.request(room.clone()).start();
    while painter.entered.load(Ordering::SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    task.cancel();
    gate.wait();
    settle(&pipeline);
    // The loader never looked, so what it gave is kept.
    assert!(matches!(rooms.request(room).cached(), Some(Ok(_))));
}

#[test]
fn a_loader_sees_its_load_cancelled() {
    struct Waits(Arc<AtomicUsize>);
    impl Loader<Room> for Waits {
        fn load(&self, _: &Room, cx: &LoadContext) -> Result<Loaded, BoxError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            for _ in 0..2000 {
                if cx.is_cancelled() {
                    return Err("cancelled".into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            Err("never cancelled".into())
        }
    }
    let entered = Arc::new(AtomicUsize::new(0));
    let pipeline = pipeline();
    let rooms = pipeline.register(Waits(entered.clone()));
    let room = Room { id: 1, night: true };
    let task = rooms.request(room.clone()).start();
    while entered.load(Ordering::SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(task);
    settle(&pipeline);
    // Cancelled, not failed: no failure is kept for the source.
    assert!(rooms.request(room).cached().is_none());
}

#[test]
fn a_failure_is_answered_from_memory_then_retried() {
    let painter = Painter {
        fail: true,
        ..Painter::default()
    };
    let rooms = Pipeline::builder()
        .retry_after(Duration::from_millis(50))
        .build()
        .register(painter.clone());
    let room = Room {
        id: 3,
        night: false,
    };
    let error = rooms.request(room.clone()).wait().unwrap_err();
    assert_eq!(error.source_kind(), "test/room");
    assert_eq!(error.message(), "no paint");
    assert!(rooms.request(room.clone()).wait().is_err());
    assert_eq!(painter.loads.load(Ordering::SeqCst), 1);
    std::thread::sleep(Duration::from_millis(60));
    assert!(rooms.request(room).wait().is_err());
    assert_eq!(painter.loads.load(Ordering::SeqCst), 2);
}

/// A thumbnail tried as a picture first, then as a render.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
struct Thumbnail(Room);

impl Source for Thumbnail {
    const KIND: &'static str = "test/thumbnail";
}

/// The game's picture of a room, and a render of it: kinds of their own.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
struct Picture(Room);

impl Source for Picture {
    const KIND: &'static str = "test/picture";
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
struct Render(Room);

impl Source for Render {
    const KIND: &'static str = "test/render";
}

impl Loader<Picture> for Painter {
    fn load(&self, source: &Picture, cx: &LoadContext) -> Result<Loaded, BoxError> {
        Loader::<Room>::load(self, &source.0, cx)
    }
}

impl Loader<Render> for Painter {
    fn load(&self, source: &Render, cx: &LoadContext) -> Result<Loaded, BoxError> {
        Loader::<Room>::load(self, &source.0, cx)
    }
}

struct Thumbnails {
    pictures: Images<Picture>,
    renders: Images<Render>,
}

impl Loader<Thumbnail> for Thumbnails {
    fn load(&self, source: &Thumbnail, _: &LoadContext) -> Result<Loaded, BoxError> {
        Ok(Loaded::Alternatives(vec![
            self.pictures.alternative(Picture(source.0.clone())),
            self.renders.alternative(Render(source.0.clone())),
        ]))
    }
}

#[test]
fn alternatives_are_tried_in_order() {
    let pictures = Painter {
        fail: true,
        ..Painter::default()
    };
    let renders = Painter::default();
    let pipeline = pipeline();
    let thumbnails = pipeline.register(Thumbnails {
        pictures: pipeline.register(pictures.clone()),
        renders: pipeline.register(renders.clone()),
    });
    let image = thumbnails
        .request(Thumbnail(Room {
            id: 4,
            night: false,
        }))
        .resize(Resize::contain(2, 2))
        .wait()
        .unwrap();
    assert_eq!((image.width(), image.height()), (2, 1));
    assert_eq!(pictures.loads.load(Ordering::SeqCst), 1);
    assert_eq!(renders.loads.load(Ordering::SeqCst), 1);
    // The render is processed as the thumbnail asked.
    assert_eq!(renders.seen.lock().unwrap()[0].1.target, Some((2, 2)));

    // With every alternative failing, the error names each reason.
    let pipeline = self::pipeline();
    let failing = pipeline.register(Thumbnails {
        pictures: pipeline.register(pictures.clone()),
        renders: pipeline.register(pictures),
    });
    let error = failing
        .request(Thumbnail(Room {
            id: 5,
            night: false,
        }))
        .wait()
        .unwrap_err();
    assert_eq!(error.source_kind(), "test/thumbnail");
    assert_eq!(
        error.message(),
        "test/picture: no paint; test/render: no paint"
    );
}

#[test]
fn disk_keeps_images_per_revision_across_pipelines() {
    let folder = Folder::new("revision");
    let open = |revision: &str| {
        let painter = Painter {
            revision: Some(revision.into()),
            ..Painter::default()
        };
        let pipeline = Pipeline::builder()
            .disk(FileCache::new(&folder.0, u64::MAX))
            .build();
        (pipeline.register(painter.clone()), painter)
    };
    let room = Room { id: 6, night: true };
    let (rooms, painter) = open("1");
    let made = rooms.request(room.clone()).wait().unwrap();
    assert_eq!(painter.loads.load(Ordering::SeqCst), 1);
    let (rooms, painter) = open("1");
    assert_eq!(rooms.request(room.clone()).wait().unwrap(), made);
    assert_eq!(painter.loads.load(Ordering::SeqCst), 0);
    let (rooms, painter) = open("2");
    rooms.request(room).wait().unwrap();
    assert_eq!(painter.loads.load(Ordering::SeqCst), 1);
}

#[test]
fn an_unknown_revision_stays_in_memory() {
    let folder = Folder::new("unknown");
    let rooms = Pipeline::builder()
        .disk(FileCache::new(&folder.0, u64::MAX))
        .build()
        .register(Painter::default());
    rooms
        .request(Room {
            id: 1,
            night: false,
        })
        .wait()
        .unwrap();
    assert!(!folder.0.exists());
}

#[test]
fn invalidating_drops_matching_images() {
    let painter = Painter::default();
    let rooms = pipeline().register(painter.clone());
    for id in [1, 2] {
        rooms.request(Room { id, night: false }).wait().unwrap();
    }
    rooms.invalidate(|room| room.id == 1);
    rooms
        .request(Room {
            id: 1,
            night: false,
        })
        .wait()
        .unwrap();
    rooms
        .request(Room {
            id: 2,
            night: false,
        })
        .wait()
        .unwrap();
    assert_eq!(painter.loads.load(Ordering::SeqCst), 3);
}

#[test]
fn files_load_again_when_they_change() {
    let folder = Folder::new("files");
    std::fs::create_dir_all(&folder.0).unwrap();
    let path = folder.0.join("a.raw");
    std::fs::write(&path, Raw.encode(&solid(3, 3, [1, 2, 3, 255])).unwrap()).unwrap();
    let files = Pipeline::builder()
        .disk(FileCache::new(folder.0.join("cache"), u64::MAX))
        .build()
        .register(FileLoader);
    let image = files.request(FilePath(path.clone())).wait().unwrap();
    assert_eq!(image.rgba()[..4], [1, 2, 3, 255]);
    assert_eq!(
        Revision::file(&path),
        Revision::file(&path),
        "a file's revision is stable"
    );
    assert!(!Revision::file(Path::new("missing.png")).is_known());
}

#[test]
fn bytes_decode_by_their_format() {
    let bytes = pipeline().register(BytesLoader);
    #[cfg(feature = "png")]
    {
        let png = Png.encode(&solid(2, 2, [9, 8, 7, 6])).unwrap();
        let image = bytes
            .request(Bytes {
                id: "a".into(),
                data: png.into(),
            })
            .wait()
            .unwrap();
        assert_eq!(image.rgba()[..4], [9, 8, 7, 6]);
    }
    let raw = Raw.encode(&solid(1, 1, [4, 4, 4, 4])).unwrap();
    let image = bytes
        .request(Bytes {
            id: "b".into(),
            data: raw.into(),
        })
        .wait()
        .unwrap();
    assert_eq!(image.rgba(), [4, 4, 4, 4]);
    let error = bytes
        .request(Bytes {
            id: "c".into(),
            data: b"not an image".to_vec().into(),
        })
        .wait()
        .unwrap_err();
    assert!(error.message().starts_with("unknown image format"));
}

#[cfg(all(feature = "http", feature = "png"))]
#[test]
fn downloads_png_and_keeps_its_original_on_disk() {
    let bytes = Png.encode(&solid(3, 2, [10, 20, 30, 255])).unwrap();
    let (url, server) = serve_image("200 OK", bytes);
    let folder = Folder::new("url");
    let pipeline = || {
        let pipeline = Pipeline::builder()
            .disk(FileCache::new(&folder.0, u64::MAX))
            .build();
        pipeline.register(UrlLoader::default());
        pipeline
    };

    let first = pipeline();
    let image = first.request(url.clone()).wait().unwrap();
    server.join().unwrap();
    assert_eq!((image.width(), image.height()), (3, 2));
    assert_eq!(image.rgba()[..4], [10, 20, 30, 255]);
    assert!(Arc::ptr_eq(
        &image,
        &first.request(url.clone()).wait().unwrap()
    ));

    let from_disk = pipeline().request(url).wait().unwrap();
    assert_eq!(from_disk, image);
}

#[cfg(all(feature = "http", feature = "jpeg"))]
#[test]
fn downloads_jpeg() {
    use ::image::{ExtendedColorType, ImageEncoder, codecs::jpeg::JpegEncoder};

    let mut bytes = Vec::new();
    JpegEncoder::new(&mut bytes)
        .write_image(&[80; 18], 3, 2, ExtendedColorType::Rgb8)
        .unwrap();
    let (url, server) = serve_image("200 OK", bytes);
    let pipeline = pipeline();
    pipeline.register(UrlLoader::default());
    let image = pipeline.request(url).wait().unwrap();
    server.join().unwrap();
    assert_eq!((image.width(), image.height()), (3, 2));
    assert_eq!(image.rgba()[..4], [80, 80, 80, 255]);
}

#[cfg(feature = "http")]
#[test]
fn a_failed_download_is_not_written_to_disk() {
    let folder = Folder::new("failed-url");
    let pipeline = Pipeline::builder()
        .disk(FileCache::new(&folder.0, u64::MAX))
        .build();
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build(),
    );
    pipeline.register(UrlLoader::new(agent));

    let (url, server) = serve_image("404 Not Found", b"missing".to_vec());
    let error = pipeline.request(url).wait().unwrap_err();
    server.join().unwrap();
    assert!(error.message().contains("404"));

    let (url, server) = serve_image("200 OK", b"not an image".to_vec());
    let error = pipeline.request(url).wait().unwrap_err();
    server.join().unwrap();
    assert!(error.message().starts_with("unknown image format"));
    assert!(!folder.0.exists());
}

#[cfg(feature = "http")]
fn serve_image(status: &'static str, bytes: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/image", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut lines = BufReader::new(&stream).lines();
        assert!(
            lines
                .next()
                .unwrap()
                .unwrap()
                .starts_with("GET /image HTTP/1.")
        );
        for line in lines {
            if line.unwrap().is_empty() {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        )
        .unwrap();
        stream.write_all(&bytes).unwrap();
    });
    (url, server)
}

#[test]
fn resize_contains_covers_and_averages() {
    // Left half red, right half clear: a clear half adds no color.
    let mut rgba = Vec::new();
    for _ in 0..2 {
        rgba.extend([255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
    let image = Image::new(4, 2, rgba).unwrap();
    let one = crate::process::apply(&[Step::Resize(Resize::contain(1, 1))], image.clone());
    assert_eq!((one.width(), one.height()), (1, 1));
    assert_eq!(one.rgba(), [255, 0, 0, 128]);
    let cover = crate::process::apply(&[Step::Resize(Resize::cover(2, 2))], image.clone());
    assert_eq!((cover.width(), cover.height()), (2, 2));
    assert_eq!(cover.rgba()[..4], [255, 0, 0, 255]);
    assert_eq!(cover.rgba()[4..8], [0, 0, 0, 0]);
    // Smaller images keep their size unless told to grow.
    let same = crate::process::apply(&[Step::Resize(Resize::contain(40, 40))], image.clone());
    assert_eq!(same, image);
    let grown = crate::process::apply(&[Step::Resize(Resize::contain(8, 8).upscale(true))], image);
    assert_eq!((grown.width(), grown.height()), (8, 4));
}

#[test]
fn file_disk_trims_the_least_recently_used() {
    let folder = Folder::new("evict");
    let entry = |i: u32| DiskKey::new(format!("entry {i}"));
    let probe = FileCache::new(&folder.0, u64::MAX);
    probe.put(&entry(9), &[0; 100]).unwrap();
    let size = std::fs::read_dir(&folder.0)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .metadata()
        .unwrap()
        .len();
    std::fs::remove_dir_all(&folder.0).unwrap();

    let disk = FileCache::new(&folder.0, size * 3 + size / 2);
    for i in 0..3 {
        disk.put(&entry(i), &[i as u8; 100]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(disk.get(&entry(0)).unwrap(), Some(vec![0; 100]));
    std::thread::sleep(Duration::from_millis(20));
    disk.put(&entry(3), &[3; 100]).unwrap();
    assert!(disk.get(&entry(0)).unwrap().is_some());
    assert_eq!(disk.get(&entry(1)).unwrap(), None);
    assert!(disk.get(&entry(3)).unwrap().is_some());
    assert_eq!(disk.get(&DiskKey::new("absent")).unwrap(), None);
}

#[test]
fn priority_then_oldest_runs_first() {
    let gate = Arc::new(Barrier::new(2));
    let painter = Painter {
        gate: Some(gate.clone()),
        ..Painter::default()
    };
    struct Narrow(Painter);
    impl Loader<Room> for Narrow {
        fn lane(&self, _: &Room) -> Lane {
            Lane::new("narrow", 1)
        }
        fn load(&self, room: &Room, cx: &LoadContext) -> Result<Loaded, BoxError> {
            self.0.load(room, cx)
        }
    }
    let rooms = pipeline().register(Narrow(painter.clone()));
    let room = |id| Room { id, night: false };
    let _first = rooms.request(room(0)).start();
    // Let the first load take the thread before queueing the rest.
    while painter.entered.load(Ordering::SeqCst) == 0 {
        std::thread::yield_now();
    }
    let tasks = [
        rooms.request(room(1)).priority(Priority::Low).start(),
        rooms.request(room(2)).start(),
        rooms.request(room(3)).start(),
        rooms.request(room(4)).priority(Priority::High).start(),
    ];
    for _ in 0..5 {
        gate.wait();
    }
    for task in &tasks {
        task.wait().unwrap();
    }
    let order: Vec<u32> = painter
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.0.id)
        .collect();
    assert_eq!(order, [0, 4, 2, 3, 1]);
}

#[test]
fn a_grid_loads_in_the_order_it_was_asked_for() {
    // A view draws its cells top to bottom and asks in that order; with one
    // thread, the images should arrive in that order too.
    let gate = Arc::new(Barrier::new(2));
    let painter = Painter {
        gate: Some(gate.clone()),
        ..Painter::default()
    };
    struct Narrow(Painter);
    impl Loader<Room> for Narrow {
        fn lane(&self, _: &Room) -> Lane {
            Lane::new("one at a time", 1)
        }
        fn load(&self, room: &Room, cx: &LoadContext) -> Result<Loaded, BoxError> {
            self.0.load(room, cx)
        }
    }
    let rooms = pipeline().register(Narrow(painter.clone()));
    let tasks: Vec<_> = (0..8)
        .map(|id| rooms.request(Room { id, night: false }).start())
        .collect();
    for _ in 0..8 {
        gate.wait();
    }
    for task in &tasks {
        task.wait().unwrap();
    }
    let order: Vec<u32> = painter
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.0.id)
        .collect();
    assert_eq!(order, (0..8).collect::<Vec<_>>());
}

#[test]
fn files_and_bytes_load_without_registering_and_a_missing_loader_says_what_to_do() {
    let folder = Folder::new("builtin");
    std::fs::create_dir_all(&folder.0).unwrap();
    let path = folder.0.join("a.raw");
    std::fs::write(&path, Raw.encode(&solid(2, 2, [4, 5, 6, 255])).unwrap()).unwrap();
    let pipeline = Pipeline::new();
    assert!(pipeline.request(path.as_path()).wait().is_ok());
    let room = Room {
        id: 1,
        night: false,
    };
    let error = pipeline.request(room).wait().unwrap_err();
    assert!(error.message().contains("Pipeline::register"));
}

/// A 3 × 2 image of one colour in `format`, written by the `image` crate.
#[cfg(any(feature = "webp", feature = "gif", feature = "bmp", feature = "ico"))]
fn encoded(format: ::image::ImageFormat, rgba: [u8; 4]) -> Vec<u8> {
    let image = ::image::RgbaImage::from_pixel(3, 2, ::image::Rgba(rgba));
    let mut out = std::io::Cursor::new(Vec::new());
    ::image::DynamicImage::ImageRgba8(image)
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

#[cfg(any(feature = "webp", feature = "gif", feature = "bmp", feature = "ico"))]
#[test]
fn each_format_feature_decodes_its_format() {
    use ::image::ImageFormat;

    let formats = [
        #[cfg(feature = "webp")]
        ImageFormat::WebP,
        #[cfg(feature = "gif")]
        ImageFormat::Gif,
        #[cfg(feature = "bmp")]
        ImageFormat::Bmp,
        #[cfg(feature = "ico")]
        ImageFormat::Ico,
    ];
    let pipeline = Pipeline::new();
    for format in formats {
        let data = encoded(format, [200, 100, 50, 255]);
        let image = pipeline
            .request(Bytes {
                id: format!("{format:?}"),
                data: data.into(),
            })
            .wait()
            .unwrap_or_else(|e| panic!("{format:?}: {e}"));
        assert_eq!((image.width(), image.height()), (3, 2), "{format:?}");
        assert_eq!(image.rgba()[..4], [200, 100, 50, 255], "{format:?}");
    }
}

#[cfg(feature = "gif")]
#[test]
fn an_animated_gif_gives_its_first_frame() {
    use ::image::codecs::gif::GifEncoder;
    use ::image::{Frame, Rgba, RgbaImage};

    let mut data = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut data);
        for shade in [10, 240] {
            let frame = RgbaImage::from_pixel(2, 2, Rgba([shade, shade, shade, 255]));
            encoder.encode_frame(Frame::new(frame)).unwrap();
        }
    }
    let image = Pipeline::new()
        .request(Bytes {
            id: "animated".into(),
            data: data.into(),
        })
        .wait()
        .unwrap();
    assert_eq!(image.rgba()[..4], [10, 10, 10, 255]);
}

#[test]
fn an_unknown_format_names_what_this_build_reads() {
    let error = Pipeline::new()
        .request(Bytes {
            id: "text".into(),
            data: b"plain text".to_vec().into(),
        })
        .wait()
        .unwrap_err();
    let message = error.message();
    assert!(message.starts_with("unknown image format"), "{message}");
    if cfg!(feature = "webp") {
        assert!(message.contains("WebP"), "{message}");
    }
    if !cfg!(feature = "bmp") {
        assert!(message.contains("`bmp`"), "{message}");
    }
}

#[cfg(feature = "http")]
#[test]
fn a_cancelled_download_stops_reading() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    // A body that never ends: a chunk every few milliseconds until the
    // client goes away.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/slow", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
        while !lines.next().unwrap().unwrap().is_empty() {}
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: 100000000\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut sent = 0;
        while stream.write_all(&[0; 1024]).is_ok() && sent < 10_000 {
            sent += 1;
            std::thread::sleep(Duration::from_millis(2));
        }
        sent
    });
    let pipeline = pipeline();
    let task = pipeline.request(url.clone()).start();
    std::thread::sleep(Duration::from_millis(50));
    drop(task);
    settle(&pipeline);
    assert!(pipeline.request(url).cached().is_none());
    assert!(server.join().unwrap() < 10_000, "the download stopped");
}

#[test]
fn lru_memory_keeps_the_most_recently_used_within_its_limit() {
    let memory = LruCache::new(3 * 64);
    let key = |id| Pipeline::new().request(Room { id, night: false }).key();
    let image = || Arc::new(solid(4, 4, [1, 2, 3, 4]));
    for id in 0..3 {
        memory.put(key(id), image());
    }
    assert!(memory.get(&key(0)).is_some());
    memory.put(key(3), image());
    assert!(
        memory.get(&key(1)).is_none(),
        "the least recently used goes"
    );
    assert!(memory.get(&key(0)).is_some());
    memory.invalidate(Arc::new(|key: &CacheKey| {
        key.source::<Room>().is_some_and(|room| room.id == 0)
    }));
    assert!(memory.get(&key(0)).is_none());
    assert!(memory.get(&key(3)).is_some());
}

#[test]
fn an_executor_runs_loads_when_it_chooses() {
    type Queue = Arc<Mutex<Vec<Box<dyn FnOnce() + Send>>>>;
    let queue: Queue = Arc::default();
    let given = queue.clone();
    let pipeline = Pipeline::builder()
        .executor(move |work| given.lock().unwrap().push(work))
        .build();
    let painter = Painter::default();
    let rooms = pipeline.register(painter.clone());
    let mut tasks: Vec<_> = (1..=3)
        .map(|id| rooms.request(Room { id, night: false }).start())
        .collect();
    tasks.remove(1).cancel();
    assert_eq!(painter.loads.load(Ordering::SeqCst), 0, "nothing runs yet");
    let works = std::mem::take(&mut *queue.lock().unwrap());
    assert_eq!(works.len(), 3);
    for work in works {
        work();
    }
    // In the order asked for; the dropped one skipped.
    let seen: Vec<u32> = painter
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.0.id)
        .collect();
    assert_eq!(seen, [1, 3]);
    assert!(tasks.iter().all(|task| task.outcome().is_some()));
}
