use rustc_hash::FxHashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

/// The themes of a language's works. Only phones show them, so books.bin does without.
pub fn write(directory: &Path, code: &str, works: impl Iterator<Item = (u32, Vec<u16>)>) {
    let themed: Vec<(u32, Vec<u16>)> =
        works.filter(|(_, themes)| !themes.is_empty()).collect();
    let file = File::create(directory.join(format!("{code}.json"))).expect("themes file");
    serde_json::to_writer(BufWriter::new(file), &themed).expect("write themes");
}

pub fn read(directory: &Path, code: &str) -> FxHashMap<u32, Vec<(u16, u8)>> {
    let Ok(file) = File::open(directory.join(format!("{code}.json"))) else {
        return FxHashMap::default();
    };
    let themed: Vec<(u32, Vec<u16>)> =
        serde_json::from_reader(BufReader::new(file)).expect("read themes");
    let supported =
        |themes: Vec<u16>| themes.into_iter().map(|theme| (theme, 1)).collect();
    themed.into_iter().map(|(work, themes)| (work, supported(themes))).collect()
}
