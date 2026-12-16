//! Print the PNG payload for three synthetic frames. No driver or desktop access.
use litedisplay::{Demo, Reader};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut reader = Reader::new(Demo::default());
    let mut since = None;

    for _ in 0..3 {
        reader.poll(0)?;
        let frame = reader.latest().ok_or("missing demo frame")?;
        let update = reader.tiles(frame.full(), since.as_ref(), 0, 32)?;

        let mut bytes = 0;
        let mut regions = Vec::new();
        for view in &update.parts {
            bytes += frame.encode_png(*view)?.len();
            let r = view.region;
            regions.push(format!("{}x{} at ({}, {})", r.width, r.height, r.x, r.y));
        }
        let kind = format!("{:?}", update.delivery);
        let line = format!("{kind:<10}  {bytes:>4} PNG bytes  {}", regions.join(", "));
        println!("{}", line.trim_end());

        // Advance only after the consumer has accepted the entire update.
        since = Some(update.token);
    }
    Ok(())
}
