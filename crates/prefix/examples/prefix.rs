//! Runs the command alone: `cargo run -p prefix --example prefix -- --days 30 --sessions 5000 --plan`.
fn main() -> anyhow::Result<()> {
    println!("{}", prefix::command(&std::env::args().skip(1).collect::<Vec<_>>())?);
    Ok(())
}
