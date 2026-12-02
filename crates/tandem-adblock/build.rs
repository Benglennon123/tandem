//! Compiles EasyList and EasyPrivacy into a serialized engine, so launch only reads it.
//! The app embeds the bytes from `$OUT_DIR/engine.dat`. The lists are kept gzipped, so
//! they stay small in the repository. See ADR 0045.

use std::io::Read;
use std::path::PathBuf;

const LISTS: [&str; 2] = ["lists/easylist.txt.gz", "lists/easyprivacy.txt.gz"];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut set = adblock::lists::FilterSet::new(false);
    for list in LISTS {
        println!("cargo:rerun-if-changed={list}");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(list)?).read_to_string(&mut text)?;
        set.add_filter_list(text, adblock::lists::ParseOptions::default());
    }
    let engine = adblock::Engine::new_with_filter_set(set);
    let out = PathBuf::from(std::env::var("OUT_DIR")?).join("engine.dat");
    std::fs::write(out, engine.serialize())?;
    Ok(())
}
