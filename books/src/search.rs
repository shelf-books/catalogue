// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::books::{Books, CardWords, Edition, TITLE_END};
use crate::words::{Pattern, allowed_typos, tokenize, typo_hashes};
use std::{cell::OnceCell, cmp::Reverse, collections::HashSet, ops::Range};

const CANDIDATES: usize = 256;

const GROWTH: usize = 5;
const FEW_MATCHES: usize = 24;

const LOOKUPS: usize = 10_000;
const BATCH: usize = 512;
const CARD_LOOKUPS: usize = 6;
const MAX_WORDS: usize = 16;
const LONG_QUERY: usize = 5;
const MAX_OMITTED: usize = 10;
const MAX_SORTED: usize = 8_000;
const MAX_TYPOS: usize = 12;
const COMMON_WORD: usize = 500;

const EXACT: f64 = 1.0;
const LONG_COMPLETION: f64 = 0.9;
const SHORT_COMPLETION: f64 = 0.75;
const ONE_TYPO: f64 = 0.72;
const TWO_TYPOS: f64 = 0.5;
const ANCHOR: f64 = 0.8;
const AUTHOR_FIELD: f64 = 0.85;

const SAME_TITLE: f64 = 1.0;
const TITLE_START: f64 = 0.5;
const IN_TITLE: f64 = 0.4;
const OTHER_TITLE: f64 = 0.6;
const EXTRA_WORD: f64 = 0.04;
const COVERAGE: f64 = 0.4;
const TITLE_AND_AUTHOR: f64 = 0.5;
const ONLY_AUTHOR: f64 = 1.0;
const SERIES_START: f64 = 0.9;
const POPULARITY: f64 = 0.95;
const COMPANION: f64 = 0.7;
const RELEVANT: f64 = 0.45;

const COMPANIONS: [&str; 24] = [
    "analysis",
    "annual",
    "box",
    "boxed",
    "bundle",
    "calendar",
    "coffret",
    "collection",
    "coloring",
    "companion",
    "gesamtausgabe",
    "guide",
    "integrale",
    "journal",
    "notes",
    "omnibus",
    "planner",
    "quiz",
    "sammelband",
    "set",
    "summary",
    "trilogie",
    "trilogy",
    "workbook",
];

pub struct Hit {
    pub edition: u32,
    pub score: f64,
}

struct Word<'a> {
    books: &'a Books,
    text: String,
    exact: Option<u32>,
    completions: Range<u32>,
    completion: f64,
    completed: OnceCell<Vec<u32>>,
    typos: Vec<(u32, f64)>,
    rarity: f64,
    uses: usize,
}

struct Match {
    term: Option<u32>,
    value: f64,
    is_completed: bool,
}

pub struct Query<'a> {
    books: &'a Books,
    words: Vec<Word<'a>>,
    wants_companion: bool,
}

struct Steps<'a>(&'a [u32]);

impl Steps<'_> {
    fn reach(&mut self, edition: u32) -> Option<u32> {
        let head = self.0.first().copied();
        if head.is_none_or(|head| head >= edition) {
            return head;
        }
        let mut step = 1;
        while step < self.0.len() && self.0[step] < edition {
            step *= 2;
        }
        let near = &self.0[..self.0.len().min(step + 1)];
        self.0 = &self.0[near.partition_point(|&known| known < edition)..];
        self.0.first().copied()
    }
}

fn next_of(lists: &mut [Steps], edition: u32) -> Option<u32> {
    let heads = lists.iter_mut().filter_map(|list| list.reach(edition));
    heads.min()
}

/// Walks the lists of several words for the editions that have all of them.
struct Shared<'a, 'w> {
    words: Vec<&'w Word<'a>>,
    lists: Vec<Vec<Steps<'w>>>,
    next: u32,
    lookups: usize,
}

impl Shared<'_, '_> {
    /// The next editions, with the completions their card must still be checked for.
    fn batch(&mut self) -> Vec<(u32, Option<Range<u32>>)> {
        let per_edition: usize = self.lists.iter().map(|lists| lists.len().max(1)).sum();
        let mut batch = Vec::new();
        while batch.len() < BATCH && self.lookups > 0 {
            self.lookups = self.lookups.saturating_sub(per_edition);
            let Some(number) = next_of(&mut self.lists[0], self.next) else {
                break;
            };
            let mut completions = None;
            self.next = number;
            for (word, lists) in self.words.iter().zip(&mut self.lists).skip(1) {
                let listed = next_of(lists, number);
                if listed != Some(number) && !word.completions.is_empty() {
                    completions = Some(word.completions.clone());
                } else {
                    self.next = self.next.max(listed.unwrap_or(u32::MAX));
                }
            }
            if self.next > number {
                continue;
            }
            self.next = number + 1;
            if completions.is_some() {
                self.lookups = self.lookups.saturating_sub(CARD_LOOKUPS);
            }
            batch.push((number, completions));
        }
        batch
    }
}

impl<'a> Query<'a> {
    pub fn new(books: &'a Books, text: &str) -> Query<'a> {
        let mut texts = tokenize(text);
        texts.truncate(MAX_WORDS);
        let wants_companion =
            texts.iter().any(|text| COMPANIONS.contains(&text.as_str()));
        let last = texts.len().saturating_sub(1);
        let words = texts.into_iter().enumerate();
        let words = words.map(|(index, text)| Word::new(books, text, index == last));
        Query { books, words: words.collect(), wants_companion }
    }

    pub fn search(
        mut self,
        limit: usize,
        accepts: impl Fn(u32, &Edition) -> bool,
    ) -> Vec<Hit> {
        if self.words.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        let mut known = HashSet::new();
        let (mut wanted, mut ranked) = (CANDIDATES, 0);
        loop {
            let found = self.candidates(wanted, &accepts);
            let more = self.ranked(&found).into_iter();
            hits.extend(more.filter(|hit| known.insert(self.group(hit))));
            if wanted / 2 >= limit || found.len() == ranked {
                break;
            }
            (wanted, ranked) = (GROWTH * wanted, found.len());
        }
        hits.truncate(limit);
        hits
    }

    fn group(&self, hit: &Hit) -> u32 {
        self.books.edition(hit.edition).group
    }

    fn candidates(
        &mut self,
        wanted: usize,
        accepts: &impl Fn(u32, &Edition) -> bool,
    ) -> Vec<u32> {
        let is_long = self.words.len() >= LONG_QUERY;
        let enough = if is_long { 1 } else { FEW_MATCHES };
        let mut found = self.with_all(&self.all_words(), wanted, LOOKUPS, accepts);
        if found.len() < enough {
            found.extend(self.without_one(accepts));
            self.words.iter_mut().for_each(Word::add_typos);
            found.extend(self.with_all(&self.all_words(), wanted, LOOKUPS, accepts));
        }
        if found.len() < enough {
            let share = wanted / self.words.len();
            let words = self.words.iter();
            found.extend(words.flat_map(|word| self.with_word(word, share, accepts)));
        }
        found.extend(self.with_title(wanted, accepts));
        found.sort_unstable();
        found.dedup();
        found
    }

    fn with_title(
        &self,
        wanted: usize,
        accepts: &impl Fn(u32, &Edition) -> bool,
    ) -> Vec<u32> {
        let title: Vec<&str> = self.words.iter().map(|word| word.text.as_str()).collect();
        let titled: Vec<u32> = self.books.titled(&title).take(LOOKUPS).collect();
        self.accepted(&titled, wanted, accepts)
    }

    fn accepted(
        &self,
        numbers: &[u32],
        wanted: usize,
        accepts: &impl Fn(u32, &Edition) -> bool,
    ) -> Vec<u32> {
        let mut found = Vec::new();
        for batch in numbers.chunks(BATCH) {
            if found.len() >= wanted {
                break;
            }
            self.books.load_editions(batch);
            let fitting = batch
                .iter()
                .copied()
                .filter(|&number| accepts(number, self.books.edition(number)));
            found.extend(fitting.take(wanted - found.len()));
        }
        found
    }

    fn all_words(&self) -> Vec<&Word<'a>> {
        self.words.iter().collect()
    }

    fn without_one(&self, accepts: &impl Fn(u32, &Edition) -> bool) -> Vec<u32> {
        if !(3..=MAX_OMITTED).contains(&self.words.len()) {
            return Vec::new();
        }
        let found = (0..self.words.len()).flat_map(|omitted| {
            let mut others = self.all_words();
            others.remove(omitted);
            self.with_all(&others, FEW_MATCHES, LOOKUPS / self.words.len(), accepts)
        });
        found.collect()
    }

    fn with_word(
        &self,
        word: &Word,
        wanted: usize,
        accepts: &impl Fn(u32, &Edition) -> bool,
    ) -> Vec<u32> {
        let lookups = LOOKUPS / self.words.len();
        let mut found = Vec::new();
        let mut add = |list: &[u32], share: usize| {
            let checked = &list[..list.len().min(lookups / share)];
            found.extend(self.accepted(checked, wanted / share, accepts));
        };
        add(word.most_popular_completed(), 1);
        for (index, list) in word.lists().iter().enumerate() {
            add(list.0, if index == 0 { 1 } else { MAX_TYPOS });
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    fn with_all(
        &self,
        words: &[&Word],
        wanted: usize,
        lookups: usize,
        accepts: &impl Fn(u32, &Edition) -> bool,
    ) -> Vec<u32> {
        if let [word] = words {
            return self.with_word(word, wanted, accepts);
        }
        let mut words = words.to_vec();
        words.sort_by_key(|word| word.uses);
        let mut lists: Vec<Vec<Steps>> = words.iter().map(|word| word.lists()).collect();
        lists[0].push(Steps(words[0].completed()));
        let mut shared = Shared { words, lists, next: 0, lookups };
        let mut found = Vec::new();
        let mut card = CardWords::default();
        while found.len() < wanted {
            let batch = shared.batch();
            if batch.is_empty() {
                break;
            }
            let numbers: Vec<u32> = batch.iter().map(|&(number, _)| number).collect();
            self.books.load_editions(&numbers);
            let unsure = batch.iter().filter(|(_, completions)| completions.is_some());
            let unsure: Vec<u32> = unsure.map(|&(number, _)| number).collect();
            self.books.load_words(&unsure);

            let fitting = batch.into_iter().filter_map(|(number, completions)| {
                let edition = self.books.edition(number);
                if let Some(completions) = completions {
                    self.books.read_words(edition, &mut card);
                    card.all().find(|term| completions.contains(term))?;
                }
                accepts(number, edition).then_some(number)
            });
            found.extend(fitting.take(wanted - found.len()));
        }
        found
    }

    fn ranked(&self, candidates: &[u32]) -> Vec<Hit> {
        self.books.load_words(candidates);
        let mut scorer = Scorer::new(self);
        let scored = candidates.iter().filter_map(|&number| scorer.scored(number));
        let mut scored: Vec<Scored> = scored.collect();
        if !self.wants_companion && scored.iter().any(Scored::is_wanted_title) {
            scored.retain(|found| found.is_named || !found.is_companion);
        }
        self.prefer_series(&mut scored);

        scored.sort_unstable_by_key(|found| {
            let titled_words = Reverse(found.titled_words);
            (found.group, found.is_foreign, titled_words, found.language)
        });
        let books = scored.chunk_by(|one, other| one.group == other.group);
        let hits = books.map(|editions| Hit {
            edition: editions[0].edition,
            score: editions.iter().map(|found| found.score).fold(f64::MIN, f64::max),
        });
        let mut hits: Vec<Hit> = hits.collect();
        hits.sort_unstable_by(|a, b| {
            b.score.total_cmp(&a.score).then(a.edition.cmp(&b.edition))
        });
        let relevant = hits.first().map_or(0.0, |hit| hit.score * RELEVANT);
        hits.retain(|hit| hit.score >= relevant);
        hits
    }

    /// Where the query names a series, its best known first volume comes first and other
    /// books of that title, like an exhibition guide, count as companions.
    fn prefer_series(&self, scored: &mut [Scored]) {
        if !scored.iter().any(|found| found.is_in_series) {
            return;
        }
        let popularity = |found: &&Scored| self.books.edition(found.edition).popularity;
        let start = scored
            .iter()
            .filter(|found| found.is_first)
            .max_by(|a, b| popularity(a).total_cmp(&popularity(b)))
            .map(|found| found.group);
        for found in scored {
            if found.is_first && start == Some(found.group) {
                found.score += SERIES_START;
            }
            if found.is_titled && !found.is_in_series && !found.is_companion {
                found.score -= COMPANION;
            }
        }
    }
}

struct Scored {
    edition: u32,
    group: u32,
    language: u8,
    score: f64,
    is_companion: bool,

    is_named: bool,

    is_foreign: bool,
    titled_words: usize,
    is_titled: bool,
    is_in_series: bool,
    is_first: bool,
}

impl Scored {
    fn is_wanted_title(&self) -> bool {
        self.is_named && !self.is_companion
    }
}

struct Scorer<'a> {
    query: &'a Query<'a>,
    rarity: f64,
    card: CardWords,
    matches: Vec<Match>,

    terms: Vec<u32>,
    joined: Vec<u32>,
}

impl<'a> Scorer<'a> {
    fn new(query: &'a Query) -> Scorer<'a> {
        Scorer {
            query,
            rarity: query.words.iter().map(|word| word.rarity).sum(),
            card: CardWords::default(),
            matches: Vec::new(),
            terms: Vec::new(),
            joined: Vec::new(),
        }
    }

    fn scored(&mut self, number: u32) -> Option<Scored> {
        let edition = self.query.books.edition(number);
        self.query.books.read_words(edition, &mut self.card);
        self.matches.clear();
        let words = self.query.words.iter();
        self.matches.extend(words.map(|word| word.best_match(&self.card)));
        let score = self.score(edition)?;

        let card = &self.card;
        let is_companion = edition.is_companion();
        let (title, subtitle) = match is_companion {
            true => (card.title.as_slice(), card.subtitle.as_slice()),
            false => (card.main_title(), &[][..]),
        };
        let is_in_series = self.is_query(&card.series);
        let articles = &self.query.books.articles;
        let own_title = without_article(card.main_title(), articles);
        Some(Scored {
            edition: number,
            group: edition.group,
            language: edition.language,
            score,
            is_companion,
            is_named: self.names(title.iter().chain(subtitle)),
            is_foreign: self.is_foreign(),
            titled_words: self.titled_words(),
            is_titled: own_title == without_article(&self.terms, articles),
            is_in_series,
            is_first: is_in_series && self.is_first_of_series(edition),
        })
    }

    fn score(&mut self, edition: &Edition) -> Option<f64> {
        let matches = &self.matches;
        let matched = matches.iter().filter(|found| found.value > 0.0).count();
        let is_anchored = matches.iter().any(|found| found.value >= ANCHOR);
        if matched == 0 || !is_anchored && matched < matches.len() {
            return None;
        }
        let share = matched as f64 / matches.len() as f64;
        let text = matches.iter().zip(&self.query.words);
        let text: f64 = text.map(|(found, word)| found.value * word.rarity).sum();
        let mut score = text / self.rarity * share * share;
        score += POPULARITY * f64::from(edition.popularity) * share;
        score += self.title_score();
        if edition.is_companion() {
            score -= COMPANION;
        }
        Some(score)
    }

    fn title_score(&mut self) -> f64 {
        let Scorer { card, matches, .. } = self;
        let count = matches.len();
        let confidence =
            matches.iter().map(|found| found.value).sum::<f64>() / count as f64;
        self.terms.clear();
        let terms = matches.iter().map(|found| found.term.unwrap_or(u32::MAX));
        self.terms.extend(terms);
        let is_completed = matches.last().is_some_and(|found| found.is_completed);

        let query = &self.terms;
        let joined = &mut self.joined;
        let articles = &self.query.books.articles;
        let mut value = |label: &[u32], title: &[u32], main: usize| {
            joined.clear();
            joined.extend(label.iter().chain(title).chain(&card.subtitle));
            let length = label.len() + title.len();
            let main = (label.len() + main).min(length);
            same_title(joined, [length, main], query, articles, is_completed)
        };
        let mut best = value(&[], &card.title, card.main_title);
        if !card.alternate.is_empty() {
            let alternate = value(&[], &card.alternate, card.main_alternate);
            best = best.max(OTHER_TITLE * alternate);
        }
        if !card.series.is_empty() {
            let labelled = value(&card.series, &card.title, card.main_title);
            best = best.max(OTHER_TITLE * labelled);
        }

        for title in card.foreign.split(|&term| term == TITLE_END) {
            let is_whole = !is_completed
                && without_article(title, articles) == without_article(query, articles);
            if is_whole && !title.is_empty() {
                best = best.max(OTHER_TITLE * SAME_TITLE);
            }
        }

        let titles = [&card.title, &card.subtitle, &card.alternate, &card.series];
        let in_titles = |term: &&u32| titles.iter().any(|title| title.contains(term));
        let titled = query.iter().filter(in_titles).count();
        let credited = query.iter().filter(|term| card.authors.contains(term)).count();
        let covered = ((titled + credited) as f64 / count as f64).min(1.0);
        let mut score = best.max(0.0) * confidence + COVERAGE * covered;
        if titled.max(credited) < count && count <= titled + credited {
            score += TITLE_AND_AUTHOR;
        }
        if credited == count && titled < count {
            score += ONLY_AUTHOR * confidence;
        }
        score
    }

    fn is_query(&self, title: &[u32]) -> bool {
        let query = self.query.words.iter().map(|word| word.exact);
        query.eq(title.iter().copied().map(Some))
    }

    fn is_first_of_series(&self, edition: &Edition) -> bool {
        let volumes = edition.series().map(|series| self.query.books.volumes(series));
        let first = volumes.and_then(|volumes| volumes.first());
        first.is_some_and(|[_, group]| *group == edition.group)
    }

    fn is_foreign(&self) -> bool {
        let found = self.matches.iter().filter_map(|found| found.term);
        let is_own = |term| self.card.own().any(|own| *own == term);
        !found.into_iter().all(is_own)
    }

    fn titled_words(&self) -> usize {
        let CardWords { title, authors, .. } = &self.card;
        let is_titled = |term: &&u32| title.contains(term) && !authors.contains(term);
        self.terms.iter().filter(is_titled).count()
    }

    fn names<'t>(&self, title: impl Iterator<Item = &'t u32>) -> bool {
        let articles = &self.query.books.articles;
        let is_found = |term: &u32| {
            let mut matches = self.matches.iter();
            matches.any(|found| found.term == Some(*term))
        };
        let mut has_words = false;
        for term in title {
            let is_word = !articles.contains(term);
            if is_word && !is_found(term) {
                return false;
            }
            has_words |= is_word;
        }
        has_words
    }
}

fn without_article<'a>(title: &'a [u32], articles: &[u32]) -> &'a [u32] {
    match title {
        [first, rest @ ..] if !rest.is_empty() && articles.contains(first) => rest,
        _ => title,
    }
}

fn same_title(
    words: &[u32],
    [length, main]: [usize; 2],
    query: &[u32],
    articles: &[u32],
    is_completed: bool,
) -> f64 {
    let is_same = |title: &[u32]| {
        without_article(title, articles) == without_article(query, articles)
    };
    let value = if !is_completed && (is_same(&words[..length]) || is_same(&words[..main]))
    {
        SAME_TITLE
    } else if words[..length].starts_with(query) {
        TITLE_START
    } else if words.windows(query.len()).any(|part| part == query) {
        IN_TITLE
    } else {
        0.0
    };
    value - (EXTRA_WORD * main.saturating_sub(query.len()) as f64).min(0.3)
}

impl<'a> Word<'a> {
    fn new(books: &'a Books, text: String, is_last: bool) -> Word<'a> {
        let terms = books;
        let exact = terms.find_term(&text);
        let exact_uses = exact.map_or(0, |term| terms.postings(term).len());
        let completions = if is_last { terms.terms_starting_with(&text) } else { 0..0 };
        let uses = exact_uses.max(terms.postings_of(&completions).len());
        let is_long = text.chars().count() >= 4;
        Word {
            books,
            text,
            exact,
            completions,
            completion: if is_long { LONG_COMPLETION } else { SHORT_COMPLETION },
            completed: OnceCell::new(),
            typos: Vec::new(),
            rarity: rarity(books, uses),
            uses,
        }
    }

    fn add_typos(&mut self) {
        if self.uses >= COMMON_WORD || !self.typos.is_empty() {
            return;
        }
        self.typos = similar(self.books, &self.text);
        let terms = self.books;
        let uses = self.typos.iter().map(|&(term, _)| terms.postings(term).len());
        self.uses += uses.sum::<usize>();
        self.rarity = rarity(self.books, self.uses);
    }

    fn value(&self, term: u32) -> f64 {
        if Some(term) == self.exact {
            return EXACT;
        }
        if self.completions.contains(&term) {
            return self.completion;
        }
        let typo = self.typos.iter().find(|(known, _)| *known == term);
        typo.map_or(0.0, |&(_, value)| value)
    }

    fn best_match(&self, card: &CardWords) -> Match {
        let mut best = (self.exact, 0.0);
        for &term in card.title.iter().chain(&card.alternate).chain(&card.series) {
            let value = self.value(term);
            if value > best.1 {
                best = (Some(term), value);
            }
            if value == EXACT {
                break;
            }
        }
        if best.1 < AUTHOR_FIELD {
            for &term in card.authors.iter().chain(&card.foreign) {
                let value = self.value(term) * AUTHOR_FIELD;
                if value > best.1 {
                    best = (Some(term), value);
                }
            }
        }
        let (term, value) = best;
        let is_completion = |term| self.completions.contains(&term);
        let is_completed = value > 0.0 && term != self.exact;
        Match {
            term,
            value,
            is_completed: is_completed && term.is_some_and(is_completion),
        }
    }

    fn lists(&self) -> Vec<Steps<'a>> {
        let typos = self.typos.iter().map(|&(term, _)| term);
        let terms = self.exact.into_iter().chain(typos);
        terms.map(|term| Steps(self.books.postings(term))).collect()
    }

    fn completed(&self) -> &[u32] {
        match self.books.postings_of(&self.completions).len() {
            0..=MAX_SORTED => self.sorted_completed(),
            _ => self.most_popular_completed(),
        }
    }

    fn most_popular_completed(&self) -> &[u32] {
        let most_popular = self.books.common_prefix(&self.completions);
        most_popular.unwrap_or_else(|| self.sorted_completed())
    }

    fn sorted_completed(&self) -> &[u32] {
        self.completed.get_or_init(|| {
            let share = MAX_SORTED / self.completions.len().max(1);
            let lists = self.completions.clone();
            let lists = lists.map(|term| self.books.postings(term));
            let mut found: Vec<u32> =
                lists.flat_map(|list| list.iter().take(share)).copied().collect();

            found.sort();
            found.dedup();
            found
        })
    }
}

fn rarity(books: &Books, uses: usize) -> f64 {
    let total = books.editions().len() as f64;
    ((total + 1.0) / (uses as f64 + 1.0)).max(1.0).ln() + 1.0
}

fn similar(books: &Books, text: &str) -> Vec<(u32, f64)> {
    let allowed = allowed_typos(text);
    if allowed == 0 || text.contains(|character: char| character.is_numeric()) {
        return Vec::new();
    }
    let hashes = typo_hashes(text, allowed).into_iter();
    let mut terms: Vec<u32> = hashes.flat_map(|hash| books.typos(hash)).collect();
    terms.sort_unstable();
    terms.dedup();
    let pattern = Pattern::new(text);
    let near = terms.into_iter().filter_map(|term| {
        let distance = pattern.distance(books.term(term), allowed)?;
        (distance > 0).then(|| (distance, Reverse(books.postings(term).len()), term))
    });
    let mut near: Vec<(usize, Reverse<usize>, u32)> = near.collect();
    near.sort_unstable();
    near.truncate(MAX_TYPOS);
    let value = |distance| if distance == 1 { ONE_TYPO } else { TWO_TYPOS };
    near.into_iter().map(|(distance, _, term)| (term, value(distance))).collect()
}
