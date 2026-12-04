use peko::{Pipeline, UrlLoader};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::args()
        .nth(1)
        .ok_or("usage: load_url <image-url>")?;
    let pipeline = Pipeline::builder().build();
    pipeline.register(UrlLoader::default());
    let image = pipeline.request(url).wait()?;
    println!("{} × {}", image.width(), image.height());
    Ok(())
}
