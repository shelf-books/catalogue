// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

use catalogue::database::{self, PART_BYTES, Writer};
use catalogue::edits;
use catalogue::libraries::{self, Source};
use catalogue::model;
use catalogue::sources::{self, Options};
use catalogue::statistics;
use catalogue::timed;
use catalogue::{LANGUAGES, authors, language_index};
use catalogue::{translations, write};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const USAGE: &str = "usage:
  catalogue sources --open-library <dir> --release <label> --output <dir> \
[--library <name>=<file>[,<file>]]... [--wikidata <file>] [--gutenberg <file>] \
[--languages en,de,...] [--parallel <languages>] [--translations <dir>]... [--work <dir>]
  catalogue extract <output>.records.gz <name>=<file>[,<file>]...
  catalogue app <books dir> <output dir> <url> <earlier ranks dir> <edits.jsonl>
  catalogue export <books dir> <output dir>
  catalogue check <dir>";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2)
}

#[derive(Default)]
struct Build {
    open_library: Option<String>,
    release: Option<String>,
    output: Option<PathBuf>,
    work: Option<PathBuf>,
    translations: Vec<PathBuf>,
    libraries: Vec<(Source, String)>,
    wikidata: Option<PathBuf>,
    gutenberg: Option<String>,
    languages: Option<String>,
    parallel: Option<usize>,
}

fn library(value: &str) -> (Source, String) {
    let (name, location) = value.split_once('=').unwrap_or_else(|| usage());
    (Source::named(name).unwrap_or_else(|| usage()), location.to_string())
}

fn parse_build(arguments: &[String]) -> Build {
    let mut build = Build::default();
    let mut arguments = arguments.iter();
    while let Some(flag) = arguments.next() {
        let value = arguments.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--open-library" => build.open_library = Some(value.clone()),
            "--release" => build.release = Some(value.clone()),
            "--output" => build.output = Some(value.into()),
            "--work" => build.work = Some(value.into()),
            "--translations" => build.translations.push(value.into()),
            "--library" => build.libraries.push(library(value)),
            "--wikidata" => build.wikidata = Some(value.into()),
            "--gutenberg" => build.gutenberg = Some(value.clone()),
            "--languages" => build.languages = Some(value.clone()),
            "--parallel" => build.parallel = value.parse().ok(),
            _ => usage(),
        }
    }
    build
}

fn built(languages: Option<&str>) -> catalogue::Built {
    let Some(codes) = languages else {
        return [true; LANGUAGES.len()];
    };
    let mut built = [false; LANGUAGES.len()];
    for code in codes.split(',') {
        let known = LANGUAGES.contains(&code);
        built[if known { language_index(code) } else { usage() }] = true;
    }
    built
}

fn build(arguments: &[String]) {
    let options = parse_build(arguments);
    let (Some(release), Some(output)) = (options.release.clone(), options.output.clone())
    else {
        usage()
    };
    let work = options.work.clone().unwrap_or_else(|| output.join("work"));
    std::fs::create_dir_all(&work).expect("create work directory");

    let Some(open_library) = options.open_library.clone() else { usage() };
    let mut catalogue = sources::build(&Options {
        source: open_library,
        work: work.clone(),
        release: release.clone(),
        libraries: options.libraries.clone(),
        cache: work.join("cache"),
        built: built(options.languages.as_deref()),
        wikidata: options.wikidata.clone(),
        gutenberg: options.gutenberg.clone(),
        translations: options.translations.clone(),
        parallel: options.parallel.unwrap_or(2),
    });
    eprintln!(
        "{}: {} editions, {} authors",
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
    let database = database::open(directory, &work).expect("open books.bin");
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

fn extract(arguments: &[String]) {
    let [output, wanted @ ..] = arguments else { usage() };
    let wanted: Vec<(Source, String)> =
        wanted.iter().map(|value| library(value)).collect();
    let Some((_, location)) = wanted.first() else { usage() };
    let sources: Vec<Source> = wanted.iter().map(|(source, _)| *source).collect();
    let shared = wanted.iter().all(|(_, known)| known == location);
    if !output.ends_with(libraries::EXTRACT) || !shared {
        usage()
    }
    let count =
        timed("extract", || libraries::extract(&sources, location, Path::new(output)));
    eprintln!("{output}: {count} records");
}

fn app(books: &Path, output: &Path, url: &str, earlier: &Path, corrections: &Path) {
    let work = output.join("work");
    std::fs::create_dir_all(&work).expect("create work directory");
    let database = timed("map books", || database::open(books, &work))
        .unwrap_or_else(|error| panic!("{}: {error}", books.display()));
    let mut catalogue = timed("read books", || model::Catalogue::read(&database));
    drop(database);
    std::fs::remove_dir_all(&work).expect("remove work directory");
    timed("edits of shlf.bid", || edits::apply(&mut catalogue, corrections));
    let build = || catalogue::app::build(&catalogue, output, url, earlier);
    let counts = timed("app catalogues", build);
    let total: usize = counts.values().map(|counts| counts.books).sum();
    eprintln!("{} of {} editions on phones", total, catalogue.editions.len());
    statistics::check(&counts, output, earlier);
}

fn export(directory: &Path, output: &Path) {
    let books = books::Books::open(directory).expect("open books.bin");
    let count = timed("export", || catalogue::export::export(&books, output));
    eprintln!("{} books as JSON", count.expect("write the export"));
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("sources") => build(&arguments[1..]),
        Some("extract") => extract(&arguments[1..]),
        Some("app") if arguments.len() == 6 => {
            let [books, output, earlier, edits] =
                [1, 2, 4, 5].map(|at| Path::new(&arguments[at]));
            app(books, output, &arguments[3], earlier, edits)
        }
        Some("export") if arguments.len() == 3 => {
            export(Path::new(&arguments[1]), Path::new(&arguments[2]))
        }
        Some("check") if arguments.len() == 2 => check(Path::new(&arguments[1])),
        _ => usage(),
    }
}
