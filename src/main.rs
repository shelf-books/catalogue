#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

use catalogue::authors;
use catalogue::database::{self, Database, PART_BYTES, Writer};
use catalogue::model::Catalogue;
use catalogue::{translations, write};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Instant;

const USAGE: &str = "usage:
  catalogue build --previous <dir> --release <label> --output <dir> \
[--translations <dir>]... [--work <dir>]
  catalogue check <dir>";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2)
}

fn peak_memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    let kilobytes: u64 = line
        .and_then(|line| line.split_whitespace().next()?.parse().ok())
        .unwrap_or_default();
    format!("{:.1} GB", kilobytes as f64 / 1e6)
}

fn timed<T>(label: &str, task: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = task();
    eprintln!("{label}: {:.1} s, peak {}", start.elapsed().as_secs_f64(), peak_memory());
    result
}

#[derive(Default)]
struct Build {
    previous: Option<PathBuf>,
    release: Option<String>,
    output: Option<PathBuf>,
    work: Option<PathBuf>,
    translations: Vec<PathBuf>,
}

fn parse_build(arguments: &[String]) -> Build {
    let mut build = Build::default();
    let mut arguments = arguments.iter();
    while let Some(flag) = arguments.next() {
        let value = arguments.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--previous" => build.previous = Some(value.into()),
            "--release" => build.release = Some(value.clone()),
            "--output" => build.output = Some(value.into()),
            "--work" => build.work = Some(value.into()),
            "--translations" => build.translations.push(value.into()),
            _ => usage(),
        }
    }
    build
}

fn build(arguments: &[String]) {
    let options = parse_build(arguments);
    let (Some(previous), Some(release), Some(output)) =
        (options.previous, options.release, options.output)
    else {
        usage()
    };
    let work = options.work.unwrap_or_else(|| output.join("work"));
    std::fs::create_dir_all(&work).expect("create work directory");

    let database = timed("map previous", || Database::open(&previous, &work))
        .unwrap_or_else(|error| panic!("{}: {error}", previous.display()));
    let mut catalogue = timed("read previous", || Catalogue::read(&database));
    drop(database);
    let _ = std::fs::remove_file(work.join("previous.bin"));
    eprintln!(
        "previous {}: {} editions, {} authors",
        catalogue.release,
        catalogue.editions.len(),
        catalogue.authors.len()
    );
    let joined = timed("authors", || authors::merge(&mut catalogue));
    eprintln!("authors joined: {joined}");
    for directory in &options.translations {
        let added =
            timed("translations", || translations::merge(&mut catalogue, directory));
        eprintln!("{}: {added:?}", directory.display());
    }
    catalogue.release = release.clone();
    let mut writer = Writer::new(&work.join("sections")).expect("create spill directory");
    timed("index", || write::sections(&mut catalogue, &mut writer));
    drop(catalogue);
    let index = timed("write", || writer.finish(&output, &release, PART_BYTES))
        .expect("write books.bin");
    eprintln!("books.bin {release}: {} bytes in {} parts", index.size, index.parts.len());
}

fn check(directory: &Path) {
    let bytes = std::fs::read(directory.join("books.json")).expect("read books.json");
    let index: database::Index =
        serde_json::from_slice(&bytes).expect("parse books.json");
    let mut whole = Sha256::new();
    for (number, part) in index.parts.iter().enumerate() {
        let bytes = std::fs::read(directory.join(part)).expect("read part");
        let digest: String =
            Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        let listed = index.part_sha256.get(number);
        assert!(listed.is_none_or(|listed| *listed == digest), "{part}: wrong checksum");
        let is_last = number + 1 == index.parts.len();
        assert!(is_last || bytes.len() == PART_BYTES, "{part}: not a whole part");
        whole.update(&bytes);
    }
    let digest: String =
        whole.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(digest, index.sha256, "books.bin: wrong checksum");
    let work =
        std::env::temp_dir().join(format!("catalogue-check-{}", std::process::id()));
    std::fs::create_dir_all(&work).expect("create work directory");
    let database = Database::open(directory, &work).expect("open books.bin");
    let rows = |name: &str, size: usize| database.bytes(name).len() / size;
    println!(
        "{}: {} bytes, {} parts, {} editions, {} books, {} authors, {} terms",
        index.release,
        index.size,
        index.parts.len(),
        rows("editions", 44),
        rows("groups", 4),
        rows("authors", 32).saturating_sub(1),
        rows("term_starts", 4).saturating_sub(1)
    );
    drop(database);
    std::fs::remove_dir_all(work).expect("remove work directory");
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("build") => build(&arguments[1..]),
        Some("check") if arguments.len() == 2 => check(Path::new(&arguments[1])),
        _ => usage(),
    }
}
