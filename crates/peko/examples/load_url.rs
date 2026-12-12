use peko::Pipeline;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::args()
        .nth(1)
        .ok_or("usage: load_url <image-url>")?;
    let image = Pipeline::new().request(url).wait()?;
    println!("{} × {}", image.width(), image.height());
    Ok(())
}
