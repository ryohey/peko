use super::*;
use gpui::{Context, IntoElement, ParentElement, Render, Styled, TestAppContext, div, px};
use peko::{BoxError, Load, LoadContext, Loaded, Request, Resize};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
struct Swatch(u8);

impl Request for Swatch {
    const KIND: &'static str = "test/swatch";
}

#[derive(Clone, Default)]
struct Swatches(Arc<AtomicUsize>);

impl Load<Swatch> for Swatches {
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
            .child(img_with(Swatch(2), |ask| ask.resize(Resize::contain(4, 4))).size(px(16.)))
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
    assert!(cx.update(|_, cx| cx.global::<Peko>().waiting.is_empty()));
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
