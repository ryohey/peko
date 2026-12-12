//! peko in the browser: a long grid of images drawn with `peko-gpui` on
//! GPUI's web platform.
//!
//! The browser gives a page one thread, so the pipeline runs its loads on
//! an executor this demo gives it: one load at a time on GPUI's foreground
//! executor, with a pause after each image to stand in for the network.
//! Scroll fast and the images scrolled past are skipped; the ones on screen
//! load first. The sample images are built into the demo.
//!
//! Built only for `wasm32-unknown-unknown`; on other targets the crate is
//! empty.

#![cfg(target_family = "wasm")]

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    App, AppContext, Bounds, Context, ObjectFit, Render, SharedString, StyledImage, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, rgb, size, uniform_list,
};
use peko::{BoxError, LoadContext, Loaded, Loader, Pipeline, Resize, Revision, Source};
use serde::Serialize;
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use wasm_bindgen::prelude::wasm_bindgen;

/// How long each image takes, standing in for the network.
const LATENCY: Duration = Duration::from_millis(120);
/// How many images the grid holds.
const IMAGES: usize = 10_000;
/// The most columns, on a wide screen.
const MAX_COLUMNS: usize = 5;
/// The fewest columns, on a phone.
const MIN_COLUMNS: usize = 2;
/// A tile's side where the screen has room for it.
const TILE: f32 = 150.;
const GAP: f32 = 8.;
/// The space left and right of the grid.
const MARGIN: f32 = 8.;

/// The sample images and the format each is in.
const SAMPLES: [(&str, &[u8]); 8] = [
    ("PNG", include_bytes!("../images/00.png")),
    ("PNG", include_bytes!("../images/01.png")),
    ("JPEG", include_bytes!("../images/02.jpg")),
    ("JPEG", include_bytes!("../images/03.jpg")),
    ("WebP", include_bytes!("../images/04.webp")),
    ("WebP", include_bytes!("../images/05.webp")),
    ("GIF", include_bytes!("../images/06.gif")),
    ("GIF, first frame", include_bytes!("../images/07.gif")),
];

/// Tile `index` of the grid. Each tile is an image of its own, so each
/// loads on its own.
#[derive(Clone, PartialEq, Eq, Hash, Serialize)]
struct Tile {
    index: usize,
}

impl Source for Tile {
    const KIND: &'static str = "demo-tile";
}

/// Makes a tile from its sample's bytes.
struct Tiles {
    stats: Arc<Stats>,
}

impl Loader<Tile> for Tiles {
    fn revision(&self, _: &Tile) -> Revision {
        Revision::fixed()
    }

    fn load(&self, tile: &Tile, _: &LoadContext) -> Result<Loaded, BoxError> {
        self.stats.loaded.fetch_add(1, Ordering::Relaxed);
        let (_, bytes) = SAMPLES[tile.index % SAMPLES.len()];
        Ok(Loaded::Bytes(bytes.into()))
    }
}

/// What the pipeline has done.
#[derive(Default)]
struct Stats {
    /// Loads started.
    started: AtomicUsize,
    /// Loads the executor has taken up, loaded or skipped.
    run: AtomicUsize,
    /// Loads that reached the loader.
    loaded: AtomicUsize,
}

/// A load the pipeline hands its executor.
type Work = Box<dyn FnOnce() + Send>;

struct Grid {
    stats: Arc<Stats>,
}

impl Grid {
    /// Runs the pipeline's loads one at a time, pausing after each image
    /// that reached the loader.
    fn new(
        stats: Arc<Stats>,
        mut works: mpsc::UnboundedReceiver<Work>,
        cx: &mut Context<Self>,
    ) -> Self {
        let run = stats.clone();
        cx.spawn(async move |grid, cx| {
            while let Some(work) = works.next().await {
                let loaded = run.loaded.load(Ordering::Relaxed);
                work();
                run.run.fetch_add(1, Ordering::Relaxed);
                if grid.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
                if run.loaded.load(Ordering::Relaxed) > loaded {
                    cx.background_executor().timer(LATENCY).await;
                }
            }
        })
        .detach();
        Self { stats }
    }
}

impl Render for Grid {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let started = self.stats.started.load(Ordering::Relaxed);
        let run = self.stats.run.load(Ordering::Relaxed);
        let loaded = self.stats.loaded.load(Ordering::Relaxed);
        let line = format!(
            "{loaded} loaded · {} skipped after scrolling past · {} waiting",
            run - loaded,
            started - run,
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x16161a))
            .text_color(rgb(0xe8e8ee))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(rgb(0x2c2c34))
                    .child(div().text_lg().child("peko in the browser"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0xa0a0ac))
                            .child(SharedString::from(format!(
                                "{} images, each taking {} ms. Scroll fast: images scrolled past are skipped, and the ones on screen load first.",
                                IMAGES,
                                LATENCY.as_millis()
                            ))),
                    )
                    .child(div().text_sm().child(SharedString::from(line))),
            )
            .child(grid(window.viewport_size().width.into()))
    }
}

/// The grid's columns and tile side for a window `width` wide: as many
/// full-size columns as fit, and on a phone, two that shrink to fit.
fn layout(width: f32) -> (usize, f32) {
    let room = (width - 2. * MARGIN).max(0.);
    let columns = (((room + GAP) / (TILE + GAP)) as usize).clamp(MIN_COLUMNS, MAX_COLUMNS);
    let side = ((room - GAP * (columns - 1) as f32) / columns as f32).min(TILE);
    (columns, side.max(1.))
}

fn grid(width: f32) -> impl IntoElement {
    let (columns, side) = layout(width);
    let mut list = uniform_list(
        "tiles",
        IMAGES.div_ceil(columns),
        move |range: std::ops::Range<usize>, _: &mut Window, _: &mut App| {
            range
                .map(|row| {
                    div()
                        .flex()
                        .justify_center()
                        .gap(px(GAP))
                        .py(px(GAP / 2.))
                        .children(
                            (row * columns..((row + 1) * columns).min(IMAGES))
                                .map(|index| tile(index, side)),
                        )
                })
                .collect::<Vec<_>>()
        },
    )
    .flex_1();
    // A sideways swipe shouldn't scroll a list that only scrolls up and
    // down; GPUI otherwise turns it into a vertical scroll.
    list.style().restrict_scroll_to_axis = Some(true);
    list
}

fn tile(index: usize, side: f32) -> impl IntoElement {
    let (format, _) = SAMPLES[index % SAMPLES.len()];
    let pixels = (TILE * 2.) as u32;
    div()
        .relative()
        .size(px(side))
        .rounded_md()
        .overflow_hidden()
        .bg(rgb(0x24242c))
        .child(
            peko_gpui::img_with(Tile { index }, move |request| {
                request.resize(Resize::cover(pixels, pixels))
            })
            .id(index)
            .size_full()
            .object_fit(ObjectFit::Cover)
            .with_loading(|| div().into_any_element()),
        )
        .child(
            div()
                .absolute()
                .left_1()
                .bottom_1()
                .px_1()
                .rounded_sm()
                .bg(gpui::rgba(0x000000b0))
                .text_xs()
                .child(SharedString::from(format!("#{index} {format}"))),
        )
}

#[wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web().run(|cx: &mut App| {
        let font = Cow::Borrowed(include_bytes!("../fonts/IBMPlexSans-Regular.ttf").as_slice());
        if let Err(error) = cx.text_system().add_fonts(vec![font]) {
            log::error!("the demo's font didn't load: {error:#}");
        }

        let stats = Arc::new(Stats::default());
        let (send, works) = mpsc::unbounded();
        let started = stats.clone();
        let pipeline = Pipeline::builder()
            .executor(move |work| {
                started.started.fetch_add(1, Ordering::Relaxed);
                let _ = send.unbounded_send(work);
            })
            .build();
        pipeline.register(Tiles {
            stats: stats.clone(),
        });
        peko_gpui::init(cx, pipeline);

        let bounds = Bounds::centered(None, size(px(900.), px(700.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| Grid::new(stats, works, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
