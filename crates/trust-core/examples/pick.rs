//! Tries the colour picker: `cargo run --release -p trust-core --example pick`. Prints what was picked.
use trust_core::picker::{Click, Options, pick};

fn main() {
    let light = std::env::args().any(|a| a == "light");
    let o = Options {
        left: Click::Edit,
        middle: Click::Copy,
        right: Click::Close,
        template: "%Rex%Grx%Blx".into(),
        show_name: std::env::args().any(|a| a == "name"),
        change_cursor: false,
        turkish: true,
        dark: !light,
    };
    println!("{:?}", pick(&o));
}
