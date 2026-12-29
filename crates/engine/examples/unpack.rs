//! Writes the unpacked bytes of a .blend file, to look at them with other programs.
fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let b = blendweigh_engine::weigh::bytes_at(&std::path::Path::new(&a[0]).into(), 0, u64::MAX >> 1)?;
    std::fs::write(&a[1], b).map_err(|e| e.to_string())
}
