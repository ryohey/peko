use super::*;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, div,
    px,
};
use peko::{BoxError, LoadContext, Loaded, Loader, Resize, Source};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
struct Swatch(u8);

impl Source for Swatch {
    const KIND: &'static str = "test/swatch";
}

#[derive(Clone, Default)]
struct Swatches(Arc<AtomicUsize>);

impl Loader<Swatch> for Swatches {
    fn load(&self, swatch: &Swatch, _: &LoadContext) -> Result<Loaded, BoxError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let pixels = (0..16 * 8).flat_map(|_| [swatch.0, 0, 0, 255]).collect();
        Ok(Loaded::Image(Image::new(16, 8, pixels).unwrap()))
    }
}

struct Board;

impl Render for Board {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(img(Swatch(1)).size(px(16.)))
            .child(
                img_with(Swatch(2), |request| request.resize(Resize::contain(4, 4))).size(px(16.)),
            )
            // The same image twice loads once.
            .child(img(Swatch(1)).size(px(8.)))
    }
}

fn shown(cx: &App) -> usize {
    cx.global::<Peko>().shown.len()
}

#[test]
fn a_drawn_request_loads_once_and_redraws_its_view() {
    let mut app = TestAppContext::single();
    app.executor().allow_parking();
    let swatches = Swatches::default();
    let pipeline = Pipeline::builder().build();
    pipeline.register(swatches.clone());
    app.update(|cx| {
        assert!(super::pipeline(cx).is_none());
        init_with_config(cx, pipeline, Config::new().drawn_image_limit(1 << 20));
        assert!(super::pipeline(cx).is_some());
    });
    let (_, cx) = app.add_window_view(|_, _| Board);
    for _ in 0..200 {
        cx.run_until_parked();
        if cx.update(|_, cx| shown(cx)) == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(cx.update(|_, cx| shown(cx)), 2);
    assert_eq!(swatches.0.load(Ordering::SeqCst), 2);
}

/// Loads that last until they are cancelled, like a slow download.
#[derive(Clone, Default)]
struct Endless {
    entered: Arc<AtomicUsize>,
    cancelled: Arc<AtomicUsize>,
}

impl Loader<Swatch> for Endless {
    fn load(&self, _: &Swatch, cx: &LoadContext) -> Result<Loaded, BoxError> {
        self.entered.fetch_add(1, Ordering::SeqCst);
        for _ in 0..2000 {
            if cx.is_cancelled() {
                self.cancelled.fetch_add(1, Ordering::SeqCst);
                return Err("cancelled".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Err("never cancelled".into())
    }
}

struct Toggle(bool);

impl Render for Toggle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let image = self.0.then(|| img(Swatch(9)).id("swatch").size(px(16.)));
        div().children(image)
    }
}

#[test]
fn an_image_no_longer_drawn_cancels_its_load() {
    let mut app = TestAppContext::single();
    app.executor().allow_parking();
    let endless = Endless::default();
    let pipeline = Pipeline::builder().build();
    pipeline.register(endless.clone());
    app.update(|cx| init(cx, pipeline.clone()));
    let (view, cx) = app.add_window_view(|_, _| Toggle(true));
    while endless.entered.load(Ordering::SeqCst) == 0 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(1));
    }
    view.update(cx, |toggle, cx| {
        toggle.0 = false;
        cx.notify();
    });
    cx.run_until_parked();
    for _ in 0..200 {
        if format!("{pipeline:?}").contains("in_flight: 0") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(format!("{pipeline:?}").contains("in_flight: 0"));
    assert_eq!(endless.cancelled.load(Ordering::SeqCst), 1);
    assert!(pipeline.request(Swatch(9)).cached().is_none());
    assert_eq!(cx.update(|_, cx| shown(cx)), 0);
}

#[test]
fn drawn_images_past_the_limit_go_least_recently_drawn_first() {
    let frame = |shade| render_image(&Image::new(2, 2, vec![shade; 16]).unwrap());
    let pipeline = Pipeline::builder().build();
    let key = |i| pipeline.request(Swatch(i)).key();
    let mut shown = Shown::new(16 * 2);
    assert!(shown.insert(key(0), frame(0)).is_empty());
    assert!(shown.insert(key(1), frame(1)).is_empty());
    assert!(shown.get(&key(0)).is_some());
    let evicted = shown.insert(key(2), frame(2));
    assert_eq!(evicted.len(), 1);
    assert!(shown.get(&key(1)).is_none());
    assert!(shown.get(&key(0)).is_some());
}
