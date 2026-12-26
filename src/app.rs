// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::dumps::Authors;
use crate::model::{Catalogue, Details, Edition};
use crate::reader::{PACKS, Ranks};
use crate::release::Series;
use crate::segment::{self, Meta, Popularity, Work};
use crate::statistics::{Counts, Languages};
use crate::{language_index, tags};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;

const OPEN_LIBRARY_COVER: u8 = 5;
const CORE_MIN_BYTES: f64 = 1_000_000.0;
const CORE_MAX_BYTES: f64 = 4_000_000.0;
const CORE_SCALE_EDITIONS: f64 = 100_000.0;
const CORE_WORKS: usize = 12_000;
const CORE_ROUNDS: usize = 8;
const FILLED: f64 = 0.97;
const MIN_PACK_BYTES: usize = 2_000_000;
const FOLDED_BYTES: usize = 1_000_000;
const MAX_NAME_BYTES: usize = 255;
const GENERAL: &str = "general";
const KEPT_SHARE: f64 = 0.62;
const MIN_KEPT: usize = 20_000;
/// The best score of the ranks, which store scores to a tenth.
const BEST_RANK_SCORE: f32 = 2000.0;
const SCORE_DIGITS: f32 = 3.0;

/// How many of a language's editions go on phones: its most popular share, but at least
/// `MIN_KEPT` or all it has.
pub fn kept(editions: usize) -> usize {
    let share = (editions as f64 * KEPT_SHARE).ceil() as usize;
    share.max(editions.min(MIN_KEPT))
}

/// One language's editions as segment works, most popular first.
struct Language<'a> {
    code: &'a str,
    editions: Vec<&'a Edition>,
    details: Vec<Details>,
    series: Vec<Series>,
    places: Vec<Option<(usize, u16)>>,
    credits: Vec<Vec<u32>>,
    authors: Authors,
    themes: Vec<Vec<(u16, u8)>>,
}

impl<'a> Language<'a> {
    fn new(catalogue: &'a Catalogue, index: usize) -> Language<'a> {
        let mut editions: Vec<&Edition> = catalogue
            .editions
            .iter()
            .filter(|edition| edition.language as usize == index && !edition.is_companion)
            .collect();
        editions.sort_by(|a, b| b.popularity.total_cmp(&a.popularity));
        editions.truncate(kept(editions.len()));
        let details = editions.iter().map(|edition| Details::unpacked(&edition.details));
        let details: Vec<Details> = details.collect();

        let works: FxHashMap<u32, u32> =
            editions.iter().map(|edition| (edition.unified, edition.work)).collect();
        let mut numbered: FxHashMap<u32, usize> = FxHashMap::default();
        let mut series = Vec::new();
        let places = editions
            .iter()
            .map(|edition| {
                let (number, position) = edition.series?;
                let slot = *numbered.entry(number).or_insert_with(|| {
                    let listed = &catalogue.series[number as usize];
                    let members = listed.volumes.iter();
                    let members = members.filter_map(|(_, unified)| works.get(unified));
                    series.push(Series {
                        name: listed.name.clone(),
                        members: members.copied().collect(),
                    });
                    series.len() - 1
                });
                Some((slot, u16::try_from(position).unwrap_or(0)))
            })
            .collect();

        let mut authors = Authors::default();
        for credit in editions.iter().flat_map(|edition| &edition.credits) {
            let born =
                catalogue.authors.get(&credit.author).map_or(0, |author| author.born);
            let name = shortened(&credit.name);
            authors.add_born(credit.author, name, u16::try_from(born).unwrap_or(0));
        }
        let credits = editions
            .iter()
            .map(|edition| edition.credits.iter().map(|credit| credit.author).collect());
        let credits = credits.collect();
        let code = &catalogue.languages[index];
        let themes = details.iter().map(|details| {
            let themes = details.themes().into_iter().filter_map(tags::theme_of);
            themes.map(|theme| (theme, 1)).collect()
        });
        let themes = themes.collect();
        Language { code, editions, details, series, places, credits, authors, themes }
    }

    fn work(&self, number: usize) -> Work<'_> {
        let (edition, details) = (self.editions[number], &self.details[number]);
        let is_open_library = edition.cover_source == OPEN_LIBRARY_COVER;
        Work {
            id: edition.work,
            title: &edition.title,
            subtitle: &edition.subtitle,
            alternate: &edition.alternate,
            authors: &self.credits[number],
            year: edition.year,
            cover: if is_open_library { edition.cover } else { 0 },
            tags: &edition.tags,
            themes: &self.themes[number],
            series: self.places[number].map(|(slot, at)| (&self.series[slot], at)),
            description: &details.description,
            translated: details.translated,
            isbns: &details.isbns,
            library_cover: (!is_open_library && edition.cover != 0)
                .then_some((edition.cover_source, edition.cover)),
        }
    }

    fn counts(&self) -> Counts {
        let is_described = |details: &&Details| !details.description.is_empty();
        let is_themed = |(edition, themes): &(&&Edition, &Vec<(u16, u8)>)| {
            !tags::chosen_themes(&edition.tags, themes).is_empty()
        };
        Counts {
            books: self.editions.len(),
            descriptions: self.details.iter().filter(is_described).count(),
            themed: self.editions.iter().zip(&self.themes).filter(is_themed).count(),
        }
    }

    /// The order of a pack: readers find a work by binary search.
    fn by_work(&self, numbers: &[usize]) -> Vec<usize> {
        let mut sorted = numbers.to_vec();
        sorted.sort_unstable_by_key(|&number| self.editions[number].work);
        sorted
    }

    fn segment(&self, pack: &str, release: &str, numbers: &[usize]) -> Vec<u8> {
        let works: Vec<Work> =
            self.by_work(numbers).into_iter().map(|number| self.work(number)).collect();
        let language = language_index(self.code);
        let meta = Meta { language, pack, month: release, base: release };
        segment::segment(&meta, &works, &[], &self.authors)
    }

    fn ranks(&self, release: &str, aliases: &[(u32, u32)]) -> Vec<u8> {
        let all: Vec<usize> = (0..self.editions.len()).collect();
        let numbers = self.by_work(&all);
        let works: Vec<Work> = numbers.iter().map(|&number| self.work(number)).collect();
        let rows: Vec<Popularity> = numbers
            .iter()
            .map(|&number| self.editions[number])
            .map(|edition| Popularity {
                id: edition.work,
                score: rank_score(edition.popularity),
                readers: edition.readers,
                ratings: u16::try_from(edition.ratings).unwrap_or(u16::MAX),
                mean_rating: f32::from(edition.rating) / 20.0,
                editions: edition.editions,
            })
            .collect();
        let language = language_index(self.code);
        segment::ranks(language, release, &works, &rows, &self.authors, aliases)
    }

    /// What the core may take: more for languages with large catalogues.
    fn core_bytes(&self) -> usize {
        let scale = (self.editions.len() as f64 / CORE_SCALE_EDITIONS).sqrt();
        (CORE_MIN_BYTES * scale).clamp(CORE_MIN_BYTES, CORE_MAX_BYTES) as usize
    }

    /// The most popular editions whose segment stays within `core_bytes`.
    fn core(&self, release: &str) -> (usize, Vec<u8>) {
        let allowed = self.core_bytes();
        let mut count = CORE_WORKS.min(self.editions.len());
        let mut best = (0, Vec::new());
        for _ in 0..CORE_ROUNDS {
            let numbers: Vec<usize> = (0..count).collect();
            let bytes = self.segment("core", release, &numbers);
            let fits = bytes.len() <= allowed;
            if fits && count >= best.0 {
                best = (count, bytes.clone());
            }
            let filled = bytes.len() as f64 >= FILLED * allowed as f64;
            if fits && (filled || count == self.editions.len()) {
                break;
            }
            let per_work = bytes.len() as f64 / count.max(1) as f64;
            let wanted = (FILLED * allowed as f64 / per_work) as usize;
            count = wanted.clamp(1, self.editions.len());
        }
        best
    }

    /// Genre packs of every edition, the core ones too; packs under `MIN_PACK_BYTES`
    /// join their parent, at last `general`.
    fn packs(&self, release: &str) -> Vec<(&'static str, Vec<u8>)> {
        let mut packs: Vec<&'static str> = (0..self.editions.len())
            .map(|number| tags::pack_slug(&self.editions[number].tags))
            .collect();
        loop {
            let built = self.build_packs(release, &packs);
            let small: Vec<&str> = built
                .iter()
                .filter(|(pack, bytes)| *pack != GENERAL && bytes.len() < MIN_PACK_BYTES)
                .map(|(pack, _)| *pack)
                .collect();
            if small.is_empty() {
                return built;
            }
            for pack in packs.iter_mut().filter(|pack| small.contains(pack)) {
                *pack = tags::parent_pack(pack).unwrap_or(GENERAL);
            }
        }
    }

    fn build_packs(
        &self,
        release: &str,
        packs: &[&'static str],
    ) -> Vec<(&'static str, Vec<u8>)> {
        let used = PACKS[1..].iter().filter(|pack| packs.contains(pack));
        let used: Vec<&'static str> = used.copied().collect();
        used.into_par_iter()
            .map(|pack| {
                let numbers =
                    packs.iter().enumerate().filter(|(_, known)| **known == pack);
                let numbers: Vec<usize> = numbers.map(|(at, _)| at).collect();
                (pack, self.segment(pack, release, &numbers))
            })
            .collect()
    }
}

fn shortened(name: &str) -> &str {
    let mut end = name.len().min(MAX_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    &name[..end]
}

/// The works that the ranks in `earlier`, of the releases apps still use, have listed.
fn shown_before(earlier: &Path, code: &str) -> FxHashSet<u32> {
    let files = std::fs::read_dir(earlier).expect("read earlier ranks").flatten();
    let prefix = format!("{code}-ranks-");
    files
        .filter(|file| file.file_name().to_string_lossy().starts_with(&prefix))
        .map(|file| Ranks::open(&file.path()).expect("earlier ranks"))
        .flat_map(|ranks| ranks.rows())
        .map(|(work, _)| work)
        .collect()
}

/// Ids a phone may still hold that now lead to another work of the language.
fn aliases(
    catalogue: &Catalogue,
    language: &Language,
    shown: &FxHashSet<u32>,
) -> Vec<(u32, u32)> {
    let works: FxHashMap<u32, u32> =
        language.editions.iter().map(|edition| (edition.unified, edition.work)).collect();
    let unified = works.iter().filter(|(unified, work)| unified != work);
    let old = catalogue
        .ids
        .iter()
        .filter_map(|(&id, unified)| Some((id, *works.get(unified)?)));
    let mut aliases: Vec<(u32, u32)> =
        unified.map(|(&unified, &work)| (unified, work)).chain(old).collect();
    aliases.retain(|(from, to)| from != to && shown.contains(from));
    aliases.sort_unstable();
    aliases.dedup_by_key(|(from, _)| *from);
    aliases
}

fn entry(
    output: &Path,
    url: &str,
    code: &str,
    pack: &str,
    release: &str,
    bytes: &[u8],
) -> Value {
    let id = format!("{code}-{pack}-{release}");
    let file = format!("{id}.bin");
    std::fs::write(output.join(&file), bytes)
        .unwrap_or_else(|error| panic!("write {file}: {error}"));
    let digest: String =
        Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    eprintln!("{file}: {} bytes", bytes.len());
    json!({
        "id": id,
        "language": code,
        "month": release,
        "pack": pack,
        "sha256": digest,
        "size": bytes.len(),
        "url": format!("{url}/{file}"),
    })
}

fn build_language(
    catalogue: &Catalogue,
    index: usize,
    output: &Path,
    url: &str,
    earlier: &Path,
) -> (Counts, Vec<Value>) {
    let language = Language::new(catalogue, index);
    let release = catalogue.release.as_str();
    let write = |pack: &str, bytes: &[u8]| {
        entry(output, url, language.code, pack, release, bytes)
    };
    let (mut core, mut bytes) = language.core(release);
    let mut packs = language.packs(release);
    let rest: usize = packs.iter().map(|(_, bytes)| bytes.len()).sum();
    if rest > 0 && rest < FOLDED_BYTES {
        core = language.editions.len();
        let all: Vec<usize> = (0..core).collect();
        bytes = language.segment("core", release, &all);
        packs.clear();
    }
    let mut entries = vec![write("core", &bytes)];
    for (pack, bytes) in packs {
        entries.push(write(pack, &bytes));
    }
    let shown = shown_before(earlier, language.code);
    let aliases = aliases(catalogue, &language, &shown);
    entries.push(write("ranks", &language.ranks(release, &aliases)));
    eprintln!(
        "{}: {} editions, {core} in the core",
        language.code,
        language.editions.len()
    );
    (language.counts(), entries)
}

/// Writes every language's core, genre packs and ranks to `output`, and `manifest.json`
/// listing them under `url`. Old ids are kept if ranks in `earlier` list them. Returns what
/// the catalogues hold.
pub fn build(
    catalogue: &Catalogue,
    output: &Path,
    url: &str,
    earlier: &Path,
) -> Languages {
    std::fs::create_dir_all(output).expect("create output directory");
    let built: Vec<(Counts, Vec<Value>)> = (0..catalogue.languages.len())
        .map(|index| build_language(catalogue, index, output, url, earlier))
        .collect();
    let counts = built.iter().map(|(counts, _)| *counts);
    let counts = catalogue.languages.iter().cloned().zip(counts).collect();
    let segments: Vec<Value> =
        built.into_iter().flat_map(|(_, entries)| entries).collect();
    let manifest = json!({
        "format": segment::VERSION,
        "month": catalogue.release,
        "segments": segments,
    });
    let text =
        serde_json::to_string_pretty(&manifest).expect("serialize manifest") + "\n";
    std::fs::write(output.join("manifest.json"), text).expect("write manifest");
    counts
}

/// books.bin keeps the logarithm of a score scaled to 0–1; the app takes the logarithm
/// itself, of a score it reads to a tenth. Three digits keep the order and compress well.
fn rank_score(popularity: f32) -> f32 {
    let score = (1.0 + BEST_RANK_SCORE).powf(popularity) - 1.0;
    let unit = 10f32.powf((score.max(1.0).log10()).floor() + 1.0 - SCORE_DIGITS);
    (score / unit).round() * unit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Credit, Series as Listed};
    use crate::sidecar::Extras;

    fn edition(work: u32, title: &str, popularity: f32) -> Edition {
        themed(work, title, popularity, [])
    }

    fn themed<const COUNT: usize>(
        work: u32,
        title: &str,
        popularity: f32,
        themes: [u16; COUNT],
    ) -> Edition {
        let details = Details {
            description: format!("{title} by the sea"),
            isbns: vec![work * 1000],
            extras: Extras {
                themes: themes.map(tags::theme_tag).to_vec(),
                ..Extras::default()
            }
            .encode(),
            ..Default::default()
        };
        Edition {
            work,
            unified: work,
            title: title.to_string(),
            credits: vec![Credit { author: 9, name: "Mira Quell".to_string() }],
            popularity,
            details: details.encode(&[]).into_boxed_slice(),
            ..Edition::default()
        }
    }

    #[test]
    fn phones_read_the_catalogues() {
        let mut second = edition(6, "Moon Harbour", 0.5);
        second.series = Some((0, 2));
        let mut first = themed(5, "Moon Garden", 0.9, [3, 0]);
        first.series = Some((0, 1));
        let catalogue = Catalogue {
            release: "2000-01-02".to_string(),
            languages: vec!["en".to_string()],
            editions: vec![first, second, edition(7, "Tide Notes", 0.1)],
            series: vec![Listed {
                name: "Moon".to_string(),
                volumes: vec![(1, 5), (2, 6)],
            }],
            ids: FxHashMap::from_iter([(3, 5), (4, 5)]),
            ..Catalogue::default()
        };
        let before = Catalogue {
            release: "2000-01-01".to_string(),
            languages: vec!["en".to_string()],
            editions: vec![edition(3, "Moon Garden", 0.9)],
            ..Catalogue::default()
        };
        let output =
            std::env::temp_dir().join(format!("app-test-{}", std::process::id()));
        let earlier = output.with_extension("earlier");
        build(&before, &earlier, "https://example.org", &earlier);
        let url = "https://example.org";
        let counts = build(&catalogue, &output, url, &earlier)["en"];
        assert_eq!((counts.books, counts.descriptions, counts.themed), (3, 3, 1));

        let read = crate::reader::Catalogue::open(&output, "en").expect("catalogue");
        assert_eq!(read.work_count(), 3);
        let book = read.book(6).expect("book");
        assert_eq!(
            (book.title.as_str(), book.authors[0].name.as_str()),
            ("Moon Harbour", "Mira Quell")
        );
        assert_eq!(read.series(6).expect("series").members, [5, 6]);
        assert_eq!(read.book(3).map(|book| book.work), Some(5));
        assert!(read.book(4).is_none(), "no phone has seen this id");
        assert_eq!(read.book(5).map(|book| book.themes), Some(vec![3, 0]));
        let core = read.segments.iter().find(|segment| segment.pack == "core");
        let scanned = core.expect("core").isbn_owners();
        assert!(scanned.iter().any(|&(isbn, _)| isbn == 6000), "{scanned:?}");
        let manifest =
            std::fs::read_to_string(output.join("manifest.json")).expect("manifest");
        assert!(manifest.contains("en-core-2000-01-02") && manifest.contains("en-ranks"));
        std::fs::remove_dir_all(output).expect("remove output");
        std::fs::remove_dir_all(earlier).expect("remove earlier");
    }

    #[test]
    fn books_almost_as_popular_keep_their_order() {
        let popularity = [1.0, 0.99, 0.98, 0.97];
        let editions =
            (1..).zip(popularity).map(|(work, share)| edition(work, "Tide", share));
        let catalogue = Catalogue {
            release: "2000-01-04".to_string(),
            languages: vec!["en".to_string()],
            editions: editions.collect(),
            ..Catalogue::default()
        };
        let output =
            std::env::temp_dir().join(format!("app-close-{}", std::process::id()));
        build(&catalogue, &output, "https://example.org", &output);

        let read = crate::reader::Catalogue::open(&output, "en").expect("catalogue");
        let scores: Vec<f64> = (1..=4).map(|work| read.score(work)).collect();
        assert!(scores.windows(2).all(|pair| pair[0] > pair[1]), "{scores:?}");
        std::fs::remove_dir_all(output).expect("remove output");
    }

    #[test]
    fn every_book_of_a_pack_is_found_however_popular_it_is() {
        let works = [40, 7, 93, 12, 58];
        let editions = works.iter().enumerate();
        let editions = editions
            .map(|(rank, &work)| edition(work, "Moon Harbour", 1.0 / (rank + 1) as f32));
        let catalogue = Catalogue {
            release: "2000-01-03".to_string(),
            languages: vec!["en".to_string()],
            editions: editions.collect(),
            ..Catalogue::default()
        };
        let output =
            std::env::temp_dir().join(format!("app-order-{}", std::process::id()));
        build(&catalogue, &output, "https://example.org", &output);

        let read = crate::reader::Catalogue::open(&output, "en").expect("catalogue");
        for work in works {
            assert_eq!(read.book(work).map(|book| book.work), Some(work));
        }
        assert!(read.score(40) > read.score(7) && read.score(12) > read.score(58));
        assert!((read.popularity(7) - 0.5).abs() < 0.001);
        std::fs::remove_dir_all(output).expect("remove output");
    }

    #[test]
    fn small_languages_keep_everything() {
        assert_eq!(kept(900), 900);
        assert_eq!(kept(MIN_KEPT + 10), MIN_KEPT);
        assert_eq!(kept(1_000_000), 620_000);
    }
}
