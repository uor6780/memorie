fn main() {
    // The interface is embedded, so a change in it has to rebuild the app.
    println!("cargo::rerun-if-changed=../../ui");
}
