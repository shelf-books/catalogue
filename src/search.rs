// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

//! Tokenizer and ranking shared with the app (`Search.kt`): same tokens, same scores.

use crate::reader::{Book, Catalogue};
pub use books::words::{
    ARTICLES, HANGUL, is_arabic, is_cjk, is_cyrillic, is_devanagari, is_greek, is_hebrew,
    is_kana, is_telugu, tokenize,
};
use rustc_hash::FxHashMap;
use std::collections::{HashMap, HashSet};

const AUTHOR_LIMIT: usize = 150;
const RERANK_DEPTH: usize = 250;
const PREFIX_EXPANSIONS: usize = 12;
const FUZZY_CANDIDATES: usize = 60;
const AUTHOR_FIELD: f64 = 0.85;
const EXACT: f64 = 1.0;
const PREFIX: f64 = 0.5;
const PHRASE: f64 = 0.4;
const LENGTH: f64 = 0.04;
const COVERAGE: f64 = 0.4;
const COMBO: f64 = 0.5;
const AUTHOR: f64 = 1.0;
const POPULARITY: f64 = 0.6;
const ALTERNATE: f64 = 0.6;
const COMPANION_PENALTY: f64 = 0.7;
const SERIES_START: f64 = 0.9;
const RELEVANCE_FLOOR: f64 = 0.45;
const ANCHOR: f64 = 0.8;
const LONG_COMPLETION: f64 = 0.9;
const SHORT_COMPLETION: f64 = 0.75;
const SPARSE_EXACT: u32 = 50;
const SPARSE_COMPLETIONS: u32 = 20;
const ONE_TYPO: f64 = 0.72;
const TWO_TYPOS: f64 = 0.5;
const RANK_POPULARITY: f64 = 0.35;
pub fn without_article(text: &str) -> &str {
    let stripped =
        ARTICLES.iter().find_map(|article| text.strip_prefix(article)?.strip_prefix(' '));
    stripped.unwrap_or(text)
}

pub fn main_title(title: &str) -> &str {
    title.split([':', ';', '(', '/']).next().unwrap_or(title)
}

pub fn edit_distance(left: &str, right: &str, limit: usize) -> usize {
    let (left, right): (Vec<char>, Vec<char>) =
        (left.chars().collect(), right.chars().collect());
    if left.len().abs_diff(right.len()) > limit {
        return limit + 1;
    }
    let mut before_previous: Option<Vec<usize>> = None;
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for i in 1..=left.len() {
        let mut current = vec![0; right.len() + 1];
        current[0] = i;
        for j in 1..=right.len() {
            let cost = usize::from(left[i - 1] != right[j - 1]);
            current[j] =
                (previous[j] + 1).min(current[j - 1] + 1).min(previous[j - 1] + cost);
            let swapped = i > 1
                && j > 1
                && left[i - 1] == right[j - 2]
                && left[i - 2] == right[j - 1];
            if let Some(earlier) = before_previous.as_ref().filter(|_| swapped) {
                current[j] = current[j].min(earlier[j - 2] + 1);
            }
        }
        if current.iter().min().is_some_and(|&least| least > limit) {
            return limit + 1;
        }
        before_previous = Some(previous);
        previous = current;
    }
    previous[right.len()]
}

pub fn allowed_typos(token: &str) -> usize {
    match token.encode_utf16().count() {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

fn transpositions(token: &str) -> Vec<String> {
    let characters: Vec<char> = token.chars().collect();
    (0..characters.len().saturating_sub(1))
        .map(|index| {
            let mut swapped = characters.clone();
            swapped.swap(index, index + 1);
            swapped.into_iter().collect()
        })
        .collect()
}

fn trigrams(term: &str) -> Vec<String> {
    let characters: Vec<char> = format!("${term}$").chars().collect();
    characters.windows(3).map(|window| window.iter().collect()).collect()
}

fn sorted_by_value<K: Ord + Copy, V: PartialOrd + Copy>(
    map: &HashMap<K, V>,
) -> Vec<(K, V)> {
    let mut entries: Vec<(K, V)> =
        map.iter().map(|(&key, &value)| (key, value)).collect();
    entries.sort_by_key(|&(key, _)| key);
    entries.sort_by(|a, b| b.1.partial_cmp(&a.1).expect("comparable"));
    entries
}

struct TermMatch {
    text: String,
    weight: f64,
}

pub struct Lookup {
    pub tokens: Vec<String>,
    matches: Vec<Vec<TermMatch>>,
}

/// Per work the best match value and the text of the term that gave it.
struct TokenScores {
    token: String,
    texts: Vec<String>,
    scores: FxHashMap<u32, (f64, usize)>,
    idf: f64,
}

impl TokenScores {
    fn score(&self, work: u32) -> Option<f64> {
        self.scores.get(&work).map(|&(value, _)| value)
    }

    fn term(&self, work: u32) -> &str {
        self.scores.get(&work).map_or(&self.token, |&(_, text)| &self.texts[text])
    }
}

pub struct Searcher<'a> {
    catalogue: &'a Catalogue,
    total: u32,
}

impl<'a> Searcher<'a> {
    pub fn new(catalogue: &'a Catalogue) -> Searcher<'a> {
        let total =
            catalogue.ranks.as_ref().map_or(catalogue.work_count(), |ranks| ranks.works);
        Searcher { catalogue, total }
    }

    fn fuzzy_terms(&self, token: &str) -> Vec<(String, usize)> {
        let limit = allowed_typos(token);
        if limit == 0 {
            return Vec::new();
        }
        let needed = (trigrams(token).len() as i64 - 3 * limit as i64).max(1) as u32;
        let variants: Vec<String> =
            std::iter::once(token.to_string()).chain(transpositions(token)).collect();
        let mut texts: Vec<String> = Vec::new();
        for segment in &self.catalogue.segments {
            let mut hits: HashMap<u32, u32> = HashMap::new();
            for variant in &variants {
                let mut variant_hits: HashMap<u32, u32> = HashMap::new();
                let grams: HashSet<String> = trigrams(variant).into_iter().collect();
                for gram in grams {
                    for term in segment.gram_terms(&gram) {
                        *variant_hits.entry(term).or_default() += 1;
                    }
                }
                for (term, count) in variant_hits {
                    let best = hits.entry(term).or_default();
                    *best = (*best).max(count);
                }
            }
            hits.retain(|_, count| *count >= needed);
            let best = sorted_by_value(&hits).into_iter().take(FUZZY_CANDIDATES);
            texts.extend(best.map(|(term, _)| segment.term_by_id(term).text));
        }
        let mut seen = HashSet::new();
        texts.retain(|text| seen.insert(text.clone()));
        texts
            .into_iter()
            .filter_map(|text| {
                let distance = edit_distance(token, &text, limit);
                (text != token && distance <= limit).then_some((text, distance))
            })
            .collect()
    }

    /// The ranks leave out words of a single book or author, so those are counted here.
    pub fn frequency(&self, text: &str) -> u32 {
        let ranks = self.catalogue.ranks.as_ref();
        ranks
            .map(|ranks| ranks.frequency(text))
            .filter(|&count| count > 0)
            .unwrap_or_else(|| self.exact_frequency(text))
    }

    fn exact_frequency(&self, text: &str) -> u32 {
        let terms =
            self.catalogue.segments.iter().filter_map(|segment| segment.term(text));
        terms.map(|term| term.frequency()).sum()
    }

    fn completions(&self, prefix: &str) -> Vec<String> {
        let mut texts: Vec<String> = Vec::new();
        for segment in &self.catalogue.segments {
            let found = segment.completions(prefix, PREFIX_EXPANSIONS);
            texts.extend(found.into_iter().map(|term| term.text));
        }
        let mut seen = HashSet::new();
        texts.retain(|text| seen.insert(text.clone()));
        let mut ranked: Vec<(String, u32)> = texts
            .into_iter()
            .map(|text| {
                let frequency = self.frequency(&text);
                (text, frequency)
            })
            .collect();
        ranked.sort_by_key(|(_, frequency)| std::cmp::Reverse(*frequency));
        ranked.into_iter().take(PREFIX_EXPANSIONS).map(|(text, _)| text).collect()
    }

    fn term_matches(&self, token: &str, is_last: bool) -> Vec<TermMatch> {
        let mut matches = Vec::new();
        let exact_frequency = self.exact_frequency(token);
        if exact_frequency > 0 {
            matches.push(TermMatch { text: token.to_string(), weight: 1.0 });
        }
        let mut completion_frequency = 0;
        let length = token.encode_utf16().count();
        if is_last && length >= 2 {
            let weight = if length >= 4 { LONG_COMPLETION } else { SHORT_COMPLETION };
            for text in self.completions(token) {
                completion_frequency += self.frequency(&text);
                matches.push(TermMatch { text, weight });
            }
        }
        let sparse = exact_frequency < SPARSE_EXACT
            && (completion_frequency < SPARSE_COMPLETIONS || exact_frequency == 0);
        if !sparse {
            return matches;
        }
        for (text, distance) in self.fuzzy_terms(token) {
            let weight = if distance == 1 { ONE_TYPO } else { TWO_TYPOS };
            matches.push(TermMatch { text, weight });
        }
        matches
    }

    fn token_scores(&self, token: &str, matches: &[TermMatch]) -> TokenScores {
        let mut scores: FxHashMap<u32, (f64, usize)> = FxHashMap::default();
        let mut offer = |work: u32, value: f64, text: usize| {
            if value > scores.get(&work).map_or(0.0, |&(best, _)| best) {
                scores.insert(work, (value, text));
            }
        };
        let mut authors = 0;
        for (text, found) in matches.iter().enumerate() {
            for (index, segment) in self.catalogue.segments.iter().enumerate() {
                let Some(term) = segment.term(&found.text) else {
                    continue;
                };
                for work in self.catalogue.visible_works(index, &term.title_works()) {
                    offer(work, found.weight, text);
                }
                for slot in term.author_slots() {
                    let over = authors >= AUTHOR_LIMIT;
                    authors += 1;
                    if over {
                        break;
                    }
                    let written = segment.author(slot).works;
                    for work in self.catalogue.visible_works(index, &written) {
                        offer(work, found.weight * AUTHOR_FIELD, text);
                    }
                }
            }
        }
        let frequencies: u32 =
            matches.iter().map(|found| self.frequency(&found.text)).sum();
        let documents = (scores.len() as u32).max(frequencies);
        let total = f64::from(self.total);
        let idf =
            ((total + 1.0) / (f64::from(documents.min(self.total)) + 1.0)).ln() + 1.0;
        let texts = matches.iter().map(|found| found.text.clone()).collect();
        TokenScores { token: token.to_string(), texts, scores, idf }
    }

    /// Works with their text score: matching every token, or at least one strongly.
    fn candidates(per_token: &[TokenScores]) -> Vec<(u32, f64)> {
        let mut found: FxHashMap<u32, (usize, usize, f64)> = FxHashMap::default();
        for entry in per_token {
            for (&work, &(value, _)) in &entry.scores {
                let (matched, anchors, text) = found.entry(work).or_default();
                *matched += 1;
                *anchors += usize::from(value >= ANCHOR);
                *text += value * entry.idf;
            }
        }
        let total_idf: f64 = per_token.iter().map(|entry| entry.idf).sum();
        let scored = found.into_iter().filter_map(|(work, (matched, anchors, text))| {
            if anchors == 0 && matched < per_token.len() {
                return None;
            }
            let coverage = matched as f64 / per_token.len() as f64;
            let score = text / total_idf * coverage * coverage;
            (score > 0.0).then_some((work, score))
        });
        scored.collect()
    }

    fn is_in_series_named(&self, book: &Book, query: &str) -> bool {
        let series = self.catalogue.series(book.work);
        series.is_some_and(|series| tokenize(&series.name).join(" ") == query)
    }

    /// The best known first volume of the series the query names, or of a longer named one
    /// by its author, as `Percy Jackson and the Olympians` is for `percy jackson`.
    fn series_start<'b>(
        &self,
        books: &'b [(Book, f64)],
        query: &str,
    ) -> Option<&'b Book> {
        let best_start = |is_named: &dyn Fn(&Book, &str) -> bool| {
            let is_start = |book: &&Book| {
                self.catalogue.series(book.work).is_some_and(|series| {
                    series.members.first() == Some(&book.work)
                        && is_named(book, &tokenize(&series.name).join(" "))
                })
            };
            let popularity = |book: &Book| self.catalogue.popularity(book.work);
            let starts = books.iter().map(|(book, _)| book).filter(is_start);
            starts.max_by(|a, b| popularity(a).total_cmp(&popularity(b)))
        };
        let named = best_start(&|_, name| name == query)?;
        let longer = format!("{query} ");
        best_start(&|book, name| {
            let is_longer = name.starts_with(&longer);
            name == query || is_longer && book.authors.first() == named.authors.first()
        })
    }

    fn query_of(book: &Book, per_token: &[TokenScores]) -> Vec<String> {
        per_token.iter().map(|entry| entry.term(book.work).to_string()).collect()
    }

    fn names(book: &Book, title: &str, per_token: &[TokenScores]) -> bool {
        let words: Vec<String> = tokenize(title)
            .into_iter()
            .filter(|word| !ARTICLES.contains(&word.as_str()))
            .collect();
        let query = Self::query_of(book, per_token);
        !words.is_empty() && words.iter().all(|word| query.contains(word))
    }

    fn without_companions(
        ranked: Vec<(Book, f64)>,
        per_token: &[TokenScores],
    ) -> Vec<(Book, f64)> {
        let tokens: Vec<&str> =
            per_token.iter().map(|entry| entry.token.as_str()).collect();
        let wants_companion = is_companion(&tokens.join(" "));
        let known_item = !wants_companion
            && ranked.iter().any(|(book, _)| {
                !book.is_companion()
                    && Self::names(book, main_title(&book.title), per_token)
            });
        if !known_item {
            return ranked;
        }
        ranked
            .into_iter()
            .filter(|(book, _)| {
                let full = format!("{} {}", book.title, book.subtitle);
                !book.is_companion() || Self::names(book, &full, per_token)
            })
            .collect()
    }

    fn bonus(&self, book: &Book, per_token: &[TokenScores], names_a_title: bool) -> f64 {
        let query = Self::query_of(book, per_token);
        let confidence: f64 = per_token
            .iter()
            .map(|entry| entry.score(book.work).unwrap_or(0.0))
            .sum::<f64>()
            / per_token.len() as f64;
        let last_token = &per_token.last().expect("tokens").token;
        let last = query.last().expect("tokens");
        let completing = last != last_token
            && (last.starts_with(last_token.as_str())
                || last_token.starts_with(last.as_str()));
        let joined_query = query.join(" ");
        let labelled = self
            .catalogue
            .series(book.work)
            .map_or(String::new(), |series| format!("{} {}", series.name, book.title));
        let titles = [
            (book.title.as_str(), 1.0),
            (book.alternate.as_str(), ALTERNATE),
            (labelled.as_str(), ALTERNATE),
        ];
        let best_title = titles
            .iter()
            .filter(|(text, _)| !text.is_empty())
            .map(|&(text, discount)| {
                title_value(text, &book.subtitle, &query, &joined_query, completing)
                    * discount
            })
            .reduce(f64::max)
            .map_or(0.0, |best| best.max(0.0));
        let all =
            format!("{labelled} {} {} {}", book.title, book.subtitle, book.alternate);
        let words: HashSet<String> = tokenize(&all).into_iter().collect();
        let author_tokens: HashSet<String> =
            book.authors.iter().flat_map(|author| tokenize(&author.name)).collect();
        let title_hits = query.iter().filter(|word| words.contains(*word)).count();
        let author_hits =
            query.iter().filter(|word| author_tokens.contains(*word)).count();
        let size = query.len();
        let mut bonus = best_title * confidence;
        bonus += COVERAGE * (1.0f64).min((title_hits + author_hits) as f64 / size as f64);
        if (1..size).contains(&title_hits) && size <= title_hits + author_hits {
            bonus += COMBO;
        }
        let is_other_word =
            completing && self.exact_frequency(last_token) >= SPARSE_EXACT;
        if author_hits == size && title_hits < size && !names_a_title && !is_other_word {
            bonus += AUTHOR * confidence;
        }
        bonus
    }

    pub fn lookup(&self, query: &str) -> Lookup {
        let tokens = tokenize(query);
        let last = tokens.len().saturating_sub(1);
        let matches = tokens
            .iter()
            .enumerate()
            .map(|(position, token)| self.term_matches(token, position == last))
            .collect();
        Lookup { tokens, matches }
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<Book> {
        let ranked = self.ranked(&self.lookup(query), limit);
        ranked.into_iter().map(|(book, _)| book).collect()
    }

    pub fn ranked(&self, lookup: &Lookup, limit: usize) -> Vec<(Book, f64)> {
        if lookup.tokens.is_empty() {
            return Vec::new();
        }
        let per_token: Vec<TokenScores> = lookup
            .tokens
            .iter()
            .zip(&lookup.matches)
            .map(|(token, matches)| self.token_scores(token, matches))
            .collect();
        let popularity = |work: u32| self.catalogue.popularity(work);
        let mut keys: Vec<(u32, f64, f64)> = Self::candidates(&per_token)
            .into_iter()
            .map(|(work, score)| {
                (work, score, score + RANK_POPULARITY * popularity(work))
            })
            .collect();
        let order = |a: &(u32, f64, f64), b: &(u32, f64, f64)| {
            b.2.total_cmp(&a.2).then(a.0.cmp(&b.0))
        };
        if keys.len() > RERANK_DEPTH {
            keys.select_nth_unstable_by(RERANK_DEPTH, order);
            keys.truncate(RERANK_DEPTH);
        }
        keys.sort_by(order);
        let joined = lookup.tokens.join(" ");
        let books: Vec<(Book, f64)> = keys
            .into_iter()
            .filter_map(|(work, score, _)| Some((self.catalogue.book(work)?, score)))
            .collect();
        let names_a_series =
            books.iter().any(|(book, _)| self.is_in_series_named(book, &joined));
        let is_about_the_series = |book: &Book| {
            names_a_series
                && without_article(&tokenize(main_title(&book.title)).join(" "))
                    == without_article(&joined)
                && !self.is_in_series_named(book, &joined)
        };
        let series_start = self.series_start(&books, &joined);
        let names_a_title = series_start
            .is_some_and(|book| tokenize(main_title(&book.title)).join(" ") == joined);
        let series_start = series_start.map(|book| book.work);
        let mut ranked: Vec<(Book, f64)> = books
            .into_iter()
            .map(|(book, score)| {
                let matched = per_token
                    .iter()
                    .filter(|entry| entry.scores.contains_key(&book.work))
                    .count() as f64
                    / per_token.len() as f64;
                let boost =
                    (RANK_POPULARITY + POPULARITY) * popularity(book.work) * matched;
                let is_companion = book.is_companion() || is_about_the_series(&book);
                let penalty = if is_companion { COMPANION_PENALTY } else { 0.0 };
                let is_start = series_start == Some(book.work);
                let score = score
                    + self.bonus(&book, &per_token, names_a_title)
                    + boost
                    + if is_start { SERIES_START } else { 0.0 }
                    - penalty;
                (book, score)
            })
            .collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).expect("comparable"));
        let ranked = Self::without_companions(ranked, &per_token);
        let best = ranked.first().map_or(0.0, |(_, score)| *score);
        ranked
            .into_iter()
            .filter(|(_, score)| *score >= RELEVANCE_FLOOR * best)
            .take(limit)
            .collect()
    }
}

pub struct Hit {
    pub work: u32,
    pub score: f64,
    pub books: Vec<Book>,
}

fn title_value(
    title: &str,
    subtitle: &str,
    query: &[String],
    joined_query: &str,
    completing: bool,
) -> f64 {
    let joined = tokenize(title).join(" ");
    let full = tokenize(&format!("{title} {subtitle}")).join(" ");
    let main = tokenize(main_title(title));
    let main_joined = main.join(" ");
    let titles = [without_article(&joined), without_article(&main_joined)];
    let value = if titles.contains(&without_article(joined_query)) && !completing {
        EXACT
    } else if joined.starts_with(joined_query) {
        PREFIX
    } else if format!(" {full} ").contains(&format!(" {joined_query} ")) {
        PHRASE
    } else {
        0.0
    };
    value - (LENGTH * main.len().saturating_sub(query.len()) as f64).min(0.3)
}

static COMPANION: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    let pattern = [
        r"box(ed)? set|collection set|books? collection|[0-9] ?books? set|gift set|",
        r"books? bundle|\buntitled\b|",
        r"\bseries ?(box|set|collection)?\s*$|",
        r"\(series\)|\b[0-9]{1,2}\s*[-–]\s*[0-9]{1,2}\b|omnibus|slipcase|",
        r"complete (series|collection|novels|saga|works)|collected (works|novels)|",
        r"trilogy|tetralogy|trilogie|gesamtausgabe|gesamtwerk|sammelband|",
        r"coffret|int[ée]grale|estuche|obras completas|colecci[óo]n completa|",
        r"colou?ring book|activity book|sticker|annual [0-9]{4}|calendar|planner|",
        r"study guide|sparknotes|cliffs ?notes|summary of|analysis of|quiz|trivia|",
        r"unofficial|companion|movie storybook|the making of|selections from|",
        r"\bappendi(x|ces)\b|\bcollection\s*$|",
        r"big book|adventure game|lesson plan|workbook|journal\s*$|notes\s*$|",
        r"\blevel [0-9]|[0-9] ?(paperback|hardcover)",
    ];
    regex::Regex::new(&format!("(?i){}", pattern.concat())).expect("companion pattern")
});

static OMNIBUS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    let articles = ["The|A|An", "Der|Die|Das", "Le|La|Les", "El|La|Los|Las"];
    let pattern = articles
        .map(|set| format!(r"^({set}) [^,&/;+]+( and| /|;) ({set}) \p{{Lu}}"))
        .join("|");
    regex::Regex::new(&pattern).expect("omnibus pattern")
});

pub fn is_companion(text: &str) -> bool {
    COMPANION.is_match(text)
}

pub fn is_omnibus(title: &str) -> bool {
    OMNIBUS.is_match(title)
}
