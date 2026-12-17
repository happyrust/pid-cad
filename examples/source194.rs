//! Read a single native symbol from stdin. Private geometry never goes to a tracked file.
use pid_parse::symbol_library::read_symbol_geometry_from_bytes;
use serde_json::json;
use std::io::{self, Read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    io::stdin()
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err("oversize symbol".into());
    }
    let geometry = read_symbol_geometry_from_bytes(&bytes)?;
    let displayed = geometry.displayed().map_err(|err| err.describe())?;
    println!(
        "{}",
        json!({
            "complete": geometry.short.is_empty() && geometry.chain_faults.is_empty(),
            "raw_count": geometry.primitives.len(),
            "displayed": displayed,
            "unit": "m"
        })
    );
    Ok(())
}
