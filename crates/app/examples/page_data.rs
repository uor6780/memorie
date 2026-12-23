//! Prints the data.js of the registered projects, to open the interface in a browser.
fn main() -> anyhow::Result<()> {
    print!("{}", app::page_data(&store::registry::list()?, ""));
    Ok(())
}
