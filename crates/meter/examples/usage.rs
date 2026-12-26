//! `memorie usage` alone, without building the rest of the program.

fn main() -> anyhow::Result<()> {
    let words: Vec<String> = std::env::args().skip(1).skip_while(|word| word == "usage").collect();
    println!("{}", meter::command(&words)?);
    Ok(())
}
