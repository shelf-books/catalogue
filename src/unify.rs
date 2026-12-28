// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

//! One book layer across the language catalogues, see docs/pipeline.md.
//!
//! Unification only links across languages: a unified work holds at most one work per
//! language, every merge checks it and the result is asserted. Within-language dedupe
//! stays in the per-language builds.

use crate::LANGUAGES;
use crate::libraries::{is_open_library, match_key};
use crate::search::is_cjk;
use crate::sidecar::Links;
use crate::works::Works;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

const VOTE_RECORDS: u32 = 2;
const VOTE_SHARE: f64 = 0.6;
const SERIES_ROUNDS: usize = 3;
const MAX_AUTHOR_GROUP: usize = 8;
const ORIGINAL_LETTERS: usize = 6;

/// One work of one catalogue. `authors` are (number, name key) and `series` the series
/// key with `position`, both as the catalogue shows them.
#[derive(Default)]
pub struct Node {
    pub language: usize,
    pub work: u32,
    pub titles: Vec<String>,
    pub links: Links,
    pub authors: Vec<(u32, String)>,
    pub series: String,
    pub position: u16,
}

impl Node {
    fn is_open_library(&self) -> bool {
        is_open_library(self.work)
    }

    fn language_known(&self) -> bool {
        !self.links.language.is_empty()
    }

    fn other_language(&self, other: &Node) -> bool {
        self.language_known()
            && other.language_known()
            && self.links.language != other.links.language
    }

    /// The original title most records name, when it holds `VOTE_SHARE` of the votes.
    fn voted_original(&self) -> Option<(&str, u32)> {
        let total: u32 = self.links.originals.iter().map(|(_, count)| count).sum();
        let (key, count) = self.links.originals.first()?;
        let share = f64::from(*count) / f64::from(total);
        (share >= VOTE_SHARE).then_some((key.as_str(), *count))
    }

    fn original_title(&self) -> Option<&str> {
        if self.links.originals.is_empty() {
            let key = self.links.original_title.as_str();
            return (!key.is_empty()).then_some(key);
        }
        self.voted_original().map(|(key, _)| key)
    }
}

fn shares_authority(left: &Node, right: &Node) -> bool {
    let theirs = &right.links.authorities;
    left.links.authorities.iter().any(|id| theirs.contains(id))
}

fn authorities_conflict(left: &Node, right: &Node) -> bool {
    let scheme = |id: &String| {
        id.split_once(':').map_or(id.clone(), |(scheme, _)| scheme.to_string())
    };
    let theirs: HashSet<String> = right.links.authorities.iter().map(scheme).collect();
    left.links.authorities.iter().any(|id| theirs.contains(&scheme(id)))
        && !shares_authority(left, right)
}

fn same_author(left: &Node, right: &Node) -> bool {
    let named = !left.links.author.is_empty() && left.links.author == right.links.author;
    shares_authority(left, right) || named && !authorities_conflict(left, right)
}

#[derive(Default)]
pub struct Stats {
    pub nodes: usize,
    pub same_id: usize,
    pub copies: usize,
    pub wikidata: usize,
    pub votes: usize,
    pub library: usize,
    pub series: usize,
    pub originals: usize,
    pub ambiguous: usize,
    pub occupied: usize,
    pub wikidata_conflicts: usize,
}

struct Clusters {
    of: Vec<usize>,
    members: Vec<Vec<usize>>,
    languages: Vec<u64>,
}

impl Clusters {
    fn new(nodes: &[Node]) -> Clusters {
        Clusters {
            of: (0..nodes.len()).collect(),
            members: (0..nodes.len()).map(|node| vec![node]).collect(),
            languages: nodes.iter().map(|node| 1u64 << node.language).collect(),
        }
    }

    /// Joins two clusters unless they share a language; true when joined.
    fn merge(&mut self, left: usize, right: usize) -> bool {
        let (left, right) = (self.of[left], self.of[right]);
        if left == right {
            return true;
        }
        if self.languages[left] & self.languages[right] != 0 {
            return false;
        }
        let (kept, moved) = if self.members[left].len() >= self.members[right].len() {
            (left, right)
        } else {
            (right, left)
        };
        let members = std::mem::take(&mut self.members[moved]);
        members.iter().for_each(|&node| self.of[node] = kept);
        self.members[kept].extend(members);
        self.languages[kept] |= self.languages[moved];
        true
    }

    fn languages_of(&self, node: usize) -> u64 {
        self.languages[self.of[node]]
    }

    fn has_open_library(&self, nodes: &[Node], node: usize) -> bool {
        self.members[self.of[node]].iter().any(|&member| nodes[member].is_open_library())
    }

    /// The one Wikidata item of a cluster: None without, Err on disagreement.
    fn wikidata(&self, nodes: &[Node], node: usize) -> Option<Result<u32, ()>> {
        let mut items = self.members[self.of[node]]
            .iter()
            .map(|&member| nodes[member].links.wikidata)
            .filter(|&item| item != 0);
        let first = items.next()?;
        Some(if items.all(|item| item == first) { Ok(first) } else { Err(()) })
    }

    /// Applies `(source, target)` proposals, one per source cluster; sources fighting over
    /// one language refuse.
    fn apply(&mut self, proposals: Vec<(usize, usize)>, refused: &mut usize) -> usize {
        let mut by_target: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (source, target) in proposals {
            by_target.entry(self.of[target]).or_default().push(source);
        }
        let mut merged = 0;
        for (target, mut sources) in by_target {
            sources.sort_unstable_by_key(|&source| self.of[source]);
            sources.dedup_by_key(|source| self.of[*source]);
            let (mut once, mut twice) = (0u64, 0u64);
            for &source in &sources {
                let languages = self.languages_of(source);
                twice |= once & languages;
                once |= languages;
            }
            let conflicting = twice | once & self.languages_of(target);
            for source in sources {
                let free = self.languages_of(source) & conflicting == 0;
                if free && self.merge(source, target) {
                    merged += 1;
                } else {
                    *refused += 1;
                }
            }
        }
        merged
    }
}

fn index_by<'a, K: std::hash::Hash + Eq>(
    nodes: &'a [Node],
    keep: impl Fn(usize) -> bool,
    keys: impl Fn(&'a Node) -> Vec<K>,
) -> HashMap<K, Vec<usize>> {
    let mut index: HashMap<K, Vec<usize>> = HashMap::new();
    for (position, node) in
        nodes.iter().enumerate().filter(|(position, _)| keep(*position))
    {
        for key in keys(node) {
            index.entry(key).or_default().push(position);
        }
    }
    index
}

fn same_ids(nodes: &[Node], clusters: &mut Clusters, stats: &mut Stats) {
    let by_work = index_by(nodes, |_| true, |node| vec![node.work]);
    for same in by_work.values().filter(|same| same.len() > 1) {
        for &node in &same[1..] {
            assert!(clusters.merge(same[0], node), "one id twice in a language");
            stats.same_id += 1;
        }
    }
}

/// Two ids of one book in one language are one book in the others too.
fn copy_merges(
    nodes: &[Node],
    copies: &[(u32, u32)],
    clusters: &mut Clusters,
    stats: &mut Stats,
) {
    let by_work = index_by(nodes, |_| true, |node| vec![node.work]);
    for (from, to) in copies {
        let (Some(from), Some(to)) = (by_work.get(from), by_work.get(to)) else {
            continue;
        };
        if !wikidata_clash(nodes, clusters, from[0], to[0]) {
            stats.copies += usize::from(clusters.merge(from[0], to[0]));
        }
    }
}

fn wikidata_merges(nodes: &[Node], clusters: &mut Clusters, stats: &mut Stats) {
    let mut by_item: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut seen = HashSet::new();
    for node in 0..nodes.len() {
        if !clusters.has_open_library(nodes, node) || !seen.insert(clusters.of[node]) {
            continue;
        }
        match clusters.wikidata(nodes, node) {
            Some(Ok(item)) => by_item.entry(item).or_default().push(node),
            Some(Err(())) => stats.wikidata_conflicts += 1,
            None => {}
        }
    }
    for group in by_item.values().filter(|group| group.len() > 1) {
        let masks = group.iter().map(|&node| clusters.languages_of(node));
        let union = masks.clone().fold(0, |union, mask| union | mask);
        if masks.map(u64::count_ones).sum::<u32>() != union.count_ones() {
            stats.ambiguous += 1;
            continue;
        }
        for &node in &group[1..] {
            assert!(clusters.merge(group[0], node), "disjoint languages merge");
            stats.wikidata += 1;
        }
    }
}

fn wikidata_clash(
    nodes: &[Node],
    clusters: &Clusters,
    left: usize,
    right: usize,
) -> bool {
    let item = |node| clusters.wikidata(nodes, node);
    match (item(left), item(right)) {
        (Some(Ok(left)), Some(Ok(right))) => left != right,
        (Some(Err(())), _) | (_, Some(Err(()))) => true,
        _ => false,
    }
}

fn distinct_clusters(
    clusters: &Clusters,
    found: impl Iterator<Item = usize>,
) -> Vec<usize> {
    let mut targets: Vec<usize> = found.map(|node| clusters.of[node]).collect();
    targets.sort_unstable();
    targets.dedup();
    targets
}

fn vote_merges(nodes: &[Node], clusters: &mut Clusters, stats: &mut Stats) {
    let open_library = |position: usize| nodes[position].is_open_library();
    let by_title = index_by(nodes, open_library, |node| {
        node.titles.iter().map(String::as_str).collect()
    });
    let mut proposals = Vec::new();
    for (position, node) in nodes.iter().enumerate() {
        if !node.is_open_library() || node.links.compilation || !node.language_known() {
            continue;
        }
        let Some((key, support)) = node.voted_original() else {
            continue;
        };
        if support < VOTE_RECORDS {
            continue;
        }
        let found = by_title.get(key).into_iter().flatten().copied().filter(|&other| {
            let candidate = &nodes[other];
            clusters.of[other] != clusters.of[position]
                && !candidate.links.compilation
                && node.other_language(candidate)
                && node.links.records <= candidate.links.records
                && same_author(node, candidate)
                && !wikidata_clash(nodes, clusters, position, other)
        });
        let found: Vec<usize> = found.collect();
        match distinct_clusters(clusters, found.iter().copied()).len() {
            0 => {}
            1 => proposals.push((position, found[0])),
            _ => stats.ambiguous += 1,
        }
    }
    stats.votes += clusters.apply(proposals, &mut stats.occupied);
}

fn library_evidence(
    nodes: &[Node],
    clusters: &Clusters,
    member: usize,
    indexes: &LibraryIndexes,
    stats: &mut Stats,
) -> Vec<usize> {
    let node = &nodes[member];
    let item = node.links.wikidata;
    let mut found: Vec<usize> = Vec::new();
    if item != 0 {
        found.extend(indexes.items.get(&item).into_iter().flatten());
    }
    let comparable = |other: &usize| node.other_language(&nodes[*other]);
    if let Some(original) = node.original_title().filter(|_| !node.links.compilation) {
        let titled = indexes.titles.get(original).into_iter().flatten().copied();
        let authored = titled.filter(|&other| shares_authority(node, &nodes[other]));
        found.extend(authored.filter(comparable));
    }
    if !node.links.series.is_empty() && node.links.position > 0 && !node.links.compilation
    {
        let key = (node.links.series.clone(), node.links.position);
        let volumes = indexes.series.get(&key).into_iter().flatten().copied();
        let authored = volumes.filter(|&other| same_author(node, &nodes[other]));
        found.extend(authored.filter(comparable));
    }
    let clashes = |other: &usize| {
        let theirs = clusters.wikidata(nodes, *other);
        item != 0 && theirs.is_some_and(|theirs| theirs != Ok(item))
    };
    if found.iter().any(clashes) {
        stats.wikidata_conflicts += 1;
        return Vec::new();
    }
    found
}

struct LibraryIndexes<'a> {
    items: HashMap<u32, Vec<usize>>,
    titles: HashMap<&'a str, Vec<usize>>,
    series: HashMap<(String, u16), Vec<usize>>,
}

fn library_merges(nodes: &[Node], clusters: &mut Clusters, stats: &mut Stats) {
    let targets: Vec<bool> =
        (0..nodes.len()).map(|node| clusters.has_open_library(nodes, node)).collect();
    let target = |position: usize| targets[position];
    let indexes = LibraryIndexes {
        items: index_by(nodes, target, |node| {
            [node.links.wikidata].into_iter().filter(|&item| item != 0).collect()
        }),
        titles: index_by(nodes, target, |node| {
            node.titles.iter().map(String::as_str).collect()
        }),
        series: index_by(nodes, target, |node| {
            let numbered = !node.links.series.is_empty() && node.links.position > 0;
            let key = (node.links.series.clone(), node.links.position);
            numbered.then_some(key).into_iter().collect()
        }),
    };
    let mut proposals = Vec::new();
    let mut unclaimed: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut seen = HashSet::new();
    for (position, &target) in targets.iter().enumerate() {
        if target || !seen.insert(clusters.of[position]) {
            continue;
        }
        let members = clusters.members[clusters.of[position]].clone();
        let found: Vec<usize> = members
            .iter()
            .flat_map(|&member| {
                library_evidence(nodes, clusters, member, &indexes, stats)
            })
            .collect();
        match distinct_clusters(clusters, found.iter().copied()).len() {
            0 => match clusters.wikidata(nodes, position) {
                Some(Ok(item)) => unclaimed.entry(item).or_default().push(position),
                Some(Err(())) => stats.wikidata_conflicts += 1,
                None => {}
            },
            1 => proposals.push((position, found[0])),
            _ => stats.ambiguous += 1,
        }
    }
    stats.library += clusters.apply(proposals, &mut stats.occupied);
    for group in unclaimed.values().filter(|group| group.len() > 1) {
        let proposals = group[1..].iter().map(|&node| (node, group[0])).collect();
        stats.library += clusters.apply(proposals, &mut stats.ambiguous);
    }
}

fn shares_writer(left: &Node, right: &Node) -> bool {
    left.authors.iter().any(|(number, name)| {
        let mut theirs = right.authors.iter();
        theirs.any(|(other, known)| number == other || !name.is_empty() && name == known)
    })
}

/// The one other book of the author whose title a translation names as its original.
fn original_of(
    nodes: &[Node],
    clusters: &Clusters,
    by_title: &HashMap<&str, Vec<usize>>,
    position: usize,
) -> Option<usize> {
    let node = &nodes[position];
    let original = node.original_title().filter(|_| !node.links.compilation)?;
    let is_wide = original.chars().any(is_cjk);
    let is_short = original.chars().count() < ORIGINAL_LETTERS || !original.contains(' ');
    if !is_wide && is_short || original == node.series || original == node.links.series {
        return None;
    }
    let found = by_title.get(original)?.iter().copied().filter(|&other| {
        let candidate = &nodes[other];
        let volumes = [node.links.position, candidate.links.position];
        candidate.language != node.language
            && !candidate.links.compilation
            && (volumes.contains(&0) || volumes[0] == volumes[1])
            && shares_writer(node, candidate)
    });
    match distinct_clusters(clusters, found.clone())[..] {
        [_] => found.clone().next(),
        _ => None,
    }
}

/// The best known translation of a language joins its original first.
fn original_merges(nodes: &[Node], clusters: &mut Clusters, stats: &mut Stats) {
    let by_title = index_by(
        nodes,
        |_| true,
        |node| node.titles.iter().map(String::as_str).collect(),
    );
    let mut proposals: Vec<(usize, usize)> = (0..nodes.len())
        .filter_map(|node| Some((node, original_of(nodes, clusters, &by_title, node)?)))
        .filter(|&(node, original)| clusters.of[node] != clusters.of[original])
        .collect();
    proposals.sort_by_key(|&(node, _)| Reverse(nodes[node].links.records));
    for (node, original) in proposals {
        if wikidata_clash(nodes, clusters, node, original) {
            stats.wikidata_conflicts += 1;
        } else if clusters.merge(node, original) {
            stats.originals += 1;
        } else {
            stats.occupied += 1;
        }
    }
}

struct Volumes<'a> {
    language: usize,
    author: &'a str,
    by_position: BTreeMap<u16, usize>,
}

/// Numbered volumes per (language, series key, first author key); positions held by two
/// works are dropped.
fn series_volumes(nodes: &[Node]) -> Vec<Volumes<'_>> {
    let mut grouped: BTreeMap<(usize, &str, &str), BTreeMap<u16, Vec<usize>>> =
        BTreeMap::new();
    for (position, node) in nodes.iter().enumerate() {
        let Some((_, author)) = node.authors.first() else {
            continue;
        };
        if node.series.is_empty() || node.position == 0 || node.links.compilation {
            continue;
        }
        let key = (node.language, node.series.as_str(), author.as_str());
        let volumes = grouped.entry(key).or_default();
        volumes.entry(node.position).or_default().push(position);
    }
    grouped
        .into_iter()
        .map(|((language, _, author), volumes)| Volumes {
            language,
            author,
            by_position: volumes
                .into_iter()
                .filter(|(_, works)| works.len() == 1)
                .map(|(volume, works)| (volume, works[0]))
                .collect(),
        })
        .collect()
}

/// Series pairs of one author in two languages with a volume at the same position in one
/// unified work and none at different positions.
fn aligned_series(clusters: &Clusters, series: &[Volumes]) -> Vec<(usize, usize)> {
    let mut by_cluster: HashMap<usize, Vec<(usize, u16)>> = HashMap::new();
    for (index, volumes) in series.iter().enumerate() {
        for (&volume, &node) in &volumes.by_position {
            by_cluster.entry(clusters.of[node]).or_default().push((index, volume));
        }
    }
    let mut counts: BTreeMap<(usize, usize), (u32, u32)> = BTreeMap::new();
    for found in by_cluster.values() {
        for &(left, left_volume) in found {
            for &(right, right_volume) in found {
                let (one, other) = (&series[left], &series[right]);
                if one.language >= other.language || one.author != other.author {
                    continue;
                }
                let count = counts.entry((left, right)).or_default();
                match left_volume == right_volume {
                    true => count.0 += 1,
                    false => count.1 += 1,
                }
            }
        }
    }
    let aligned: Vec<(usize, usize)> = counts
        .into_iter()
        .filter(|(_, (agree, disagree))| *agree > 0 && *disagree == 0)
        .map(|(pair, _)| pair)
        .collect();
    let mut partners: HashMap<(usize, usize), u32> = HashMap::new();
    for &(left, right) in &aligned {
        *partners.entry((left, series[right].language)).or_default() += 1;
        *partners.entry((right, series[left].language)).or_default() += 1;
    }
    let unique =
        |index: usize, other: usize| partners[&(index, series[other].language)] == 1;
    aligned
        .into_iter()
        .filter(|&(left, right)| unique(left, right) && unique(right, left))
        .collect()
}

/// Aligned series join their other volumes position by position (translated series names:
/// Scheibenwelt = Discworld); repeated while new anchors appear, each pair proposed once.
fn series_merges(nodes: &[Node], clusters: &mut Clusters, stats: &mut Stats) {
    let series = series_volumes(nodes);
    let mut proposed = HashSet::new();
    for _ in 0..SERIES_ROUNDS {
        let mut proposals = Vec::new();
        for (left, right) in aligned_series(clusters, &series) {
            let theirs = &series[right].by_position;
            for (volume, &node) in &series[left].by_position {
                let Some(&other) = theirs.get(volume) else {
                    continue;
                };
                let apart = clusters.of[node] != clusters.of[other];
                let fresh = apart && proposed.insert((node, other));
                if fresh && !wikidata_clash(nodes, clusters, node, other) {
                    proposals.push((node, other));
                }
            }
        }
        let merged = clusters.apply(proposals, &mut stats.occupied);
        stats.series += merged;
        if merged == 0 {
            break;
        }
    }
}

/// The Wikidata item and year of birth of an author, empty and 0 when unknown.
pub type Identity = (String, u32);

/// Namesakes like the novelist and the politician Robin Cook. One person with two items has
/// the same year of birth in both.
fn are_namesakes(left: &Identity, right: &Identity) -> bool {
    let is_same_age = left.1 > 0 && left.1 == right.1;
    !left.0.is_empty() && !right.0.is_empty() && left.0 != right.0 && !is_same_age
}

/// Author numbers with one name key credited in one unified work are one person (twin Open
/// Library records, library ids); groups over `MAX_AUTHOR_GROUP` are kept apart.
fn author_aliases(
    nodes: &[Node],
    clusters: &Clusters,
    identities: &HashMap<u32, Identity>,
) -> Vec<(u32, u32)> {
    let mut identities = identities.clone();
    let mut parent: HashMap<u32, u32> = HashMap::new();
    fn root(parent: &mut HashMap<u32, u32>, mut number: u32) -> u32 {
        while let Some(&up) = parent.get(&number).filter(|&&up| up != number) {
            number = up;
        }
        number
    }
    for members in clusters.members.iter().filter(|members| !members.is_empty()) {
        let mut named: HashMap<&str, u32> = HashMap::new();
        let credits = members.iter().flat_map(|&node| &nodes[node].authors);
        for (number, key) in credits.filter(|(_, key)| !key.is_empty()) {
            let first = *named.entry(key.as_str()).or_insert(*number);
            let (left, right) = (root(&mut parent, first), root(&mut parent, *number));
            let (kept, joined) = (left.min(right), left.max(right));
            let theirs = identities.get(&joined).cloned().unwrap_or_default();
            let ours = identities.entry(kept).or_default();
            if left == right || are_namesakes(ours, &theirs) {
                continue;
            }
            if ours.0.is_empty() {
                *ours = theirs;
            }
            parent.insert(joined, kept);
        }
    }
    let numbers: Vec<u32> = parent.keys().copied().collect();
    let mut groups: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for number in numbers {
        let top = root(&mut parent, number);
        groups.entry(top).or_insert_with(|| vec![top]).push(number);
    }
    let mut aliases: Vec<(u32, u32)> = groups
        .into_values()
        .filter(|group| group.len() <= MAX_AUTHOR_GROUP)
        .flat_map(|group| {
            let open_library =
                group.iter().copied().filter(|&n| is_open_library(n)).min();
            let canonical = open_library.or(group.iter().copied().min()).expect("group");
            group
                .into_iter()
                .filter(move |&number| number != canonical)
                .map(move |number| (number, canonical))
        })
        .collect();
    aliases.sort_unstable();
    aliases
}

fn assert_invariant(nodes: &[Node], clusters: &Clusters) {
    let mut placed = 0;
    for members in &clusters.members {
        let languages: HashSet<usize> =
            members.iter().map(|&node| nodes[node].language).collect();
        assert_eq!(
            languages.len(),
            members.len(),
            "two works of one language in a unified work"
        );
        assert!(
            members.len() <= LANGUAGES.len(),
            "unified work larger than the languages"
        );
        placed += members.len();
    }
    assert_eq!(placed, nodes.len(), "every work placed once");
}

fn unified_id(nodes: &[Node], members: &[usize]) -> u32 {
    let works = || members.iter().map(|&node| nodes[node].work);
    let open_library = works().filter(|&work| is_open_library(work)).min();
    open_library.or_else(|| works().min()).expect("members")
}

/// `copies` are the ids each language merged into another one.
pub fn unify(
    nodes: &[Node],
    copies: &[(u32, u32)],
    identities: &HashMap<u32, Identity>,
) -> (Works, Stats) {
    let mut stats = Stats { nodes: nodes.len(), ..Stats::default() };
    let mut clusters = Clusters::new(nodes);
    same_ids(nodes, &mut clusters, &mut stats);
    wikidata_merges(nodes, &mut clusters, &mut stats);
    copy_merges(nodes, copies, &mut clusters, &mut stats);
    vote_merges(nodes, &mut clusters, &mut stats);
    library_merges(nodes, &mut clusters, &mut stats);
    series_merges(nodes, &mut clusters, &mut stats);
    original_merges(nodes, &mut clusters, &mut stats);
    assert_invariant(nodes, &clusters);

    let mut works: Vec<(u32, Vec<(u8, u32)>)> = clusters
        .members
        .iter()
        .filter(|members| members.len() > 1)
        .map(|members| {
            let mut placed: Vec<(u8, u32)> = members
                .iter()
                .map(|&node| (nodes[node].language as u8, nodes[node].work))
                .collect();
            placed.sort_unstable();
            (unified_id(nodes, members), placed)
        })
        .collect();
    works.sort_unstable();
    let languages = LANGUAGES.iter().map(|code| code.to_string()).collect();
    let works = Works {
        languages,
        works,
        aliases: Vec::new(),
        authors: author_aliases(nodes, &clusters, identities),
    };
    (works, stats)
}

pub fn title_keys(title: &str, alternate: &str) -> Vec<String> {
    let mut keys: Vec<String> = [title, alternate]
        .into_iter()
        .map(match_key)
        .filter(|key| !key.is_empty())
        .collect();
    keys.dedup();
    keys
}

pub fn summary(works: &Works, stats: &Stats) -> String {
    let mut sizes: BTreeMap<usize, usize> = BTreeMap::new();
    for (_, members) in &works.works {
        *sizes.entry(members.len()).or_default() += 1;
    }
    let histogram: Vec<String> =
        sizes.iter().map(|(languages, count)| format!("{languages}: {count}")).collect();
    let linked: usize = sizes.iter().map(|(languages, count)| languages * count).sum();
    let unified = stats.nodes - linked + works.works.len();
    format!(
        "| Unify | Count |\n|---|---|\n\
         | works (all catalogues) | {} |\n| unified works | {unified} |\n\
         | multi-language works | {} |\n| languages per work | {} |\n\
         | links: same id / Wikidata / copies / votes / library / series / originals \
         | {} / {} / {} / {} / {} / {} / {} |\n\
         | refused: ambiguous / language taken / Wikidata conflict | {} / {} / {} |\n\
         | aliases / author aliases | {} / {} |\n",
        stats.nodes,
        works.works.len(),
        histogram.join(", "),
        stats.same_id,
        stats.wikidata,
        stats.copies,
        stats.votes,
        stats.library,
        stats.series,
        stats.originals,
        stats.ambiguous,
        stats.occupied,
        stats.wikidata_conflicts,
        works.aliases.len(),
        works.authors.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language_index;
    use crate::libraries::SYNTHETIC;

    const LIBRARY: u32 = SYNTHETIC;

    fn node(language: &str, work: u32, title: &str) -> Node {
        Node {
            language: language_index(language),
            work,
            titles: title_keys(title, ""),
            links: Links {
                work,
                author: "austen jane".to_string(),
                authorities: vec!["viaf:102333412".to_string()],
                language: language.to_string(),
                records: 1,
                ..Links::default()
            },
            authors: vec![(1, "austen jane".to_string())],
            ..Node::default()
        }
    }

    fn voted(mut node: Node, votes: &[(&str, u32)]) -> Node {
        node.links.originals =
            votes.iter().map(|&(key, count)| (key.to_string(), count)).collect();
        node.links.records = votes.iter().map(|(_, count)| count).sum();
        node
    }

    fn item(mut node: Node, wikidata: u32) -> Node {
        node.links.wikidata = wikidata;
        node
    }

    fn unified(nodes: &[Node]) -> Works {
        unify(nodes, &[], &HashMap::new()).0
    }

    fn group_of(works: &Works, work: u32) -> Option<u32> {
        works.unified_ids().get(&work).copied()
    }

    #[test]
    fn translations_link() {
        let mut original = item(node("en", 30, "Dune"), 100);
        original.links.records = 50;
        let nodes = [
            original,
            node("fr", 30, "Dune"),
            item(node("de", 31, "Der Wüstenplanet"), 100),
            voted(node("es", 32, "Duna"), &[("dune", 3)]),
            voted(node("pl", LIBRARY + 7, "Diuna"), &[("dune", 1)]),
            node("ja", LIBRARY + 8, "デューン"),
        ];
        let works = unified(&nodes);
        assert_eq!(works.works.len(), 1);
        let (id, members) = &works.works[0];
        assert_eq!(*id, 30);
        let languages: Vec<u8> = members.iter().map(|&(language, _)| language).collect();
        assert_eq!(languages.len(), 5);
        assert_eq!(group_of(&works, LIBRARY + 8), None);
    }

    #[test]
    fn persuasion_emma_original_title_trap() {
        let mut emma = node("en", 10, "Emma");
        let mut persuasion = node("en", 11, "Persuasion");
        (emma.links.records, persuasion.links.records) = (40, 40);
        let nodes = [
            emma,
            persuasion,
            voted(node("de", LIBRARY + 1, "Emma"), &[("emma", 2), ("persuasion", 1)]),
            voted(node("fr", LIBRARY + 2, "Persuasion"), &[("persuasion", 1)]),
            voted(node("es", 12, "Emma"), &[("emma", 2), ("persuasion", 1)]),
            voted(
                node("sv", 15, "Emma eller Persuasion"),
                &[("persuasion", 1), ("emma", 1)],
            ),
        ];
        let works = unified(&nodes);
        assert_eq!(group_of(&works, LIBRARY + 1), Some(10));
        assert_eq!(group_of(&works, 12), Some(10));
        assert_eq!(group_of(&works, LIBRARY + 2), Some(11));
        assert_eq!(group_of(&works, 15), None);
        assert_ne!(group_of(&works, 10), group_of(&works, 11));
    }

    #[test]
    fn library_translations_join_the_library_book_they_name() {
        let by = |mut node: Node, author: u32, name: &str| {
            node.links.authorities.clear();
            node.authors = vec![(author, name.to_string())];
            node
        };
        let quiet = "Das stille Hafengasthaus";
        let original = [("stille hafengasthaus", 1)];
        let nodes = [
            by(node("de", LIBRARY + 1, quiet), 1, "mara vell"),
            by(voted(node("pl", LIBRARY + 2, "Cicha"), &original), 2, "mara vell"),
            by(voted(node("cs", LIBRARY + 3, "Ticho"), &original), 3, "jonas vell"),
            node("fr", 40, "Calme"),
        ];
        let works = unify(&nodes, &[(40, LIBRARY + 1)], &HashMap::new()).0;
        assert_eq!(group_of(&works, LIBRARY + 2), Some(40));
        assert_eq!(group_of(&works, LIBRARY + 1), Some(40));
        assert_eq!(group_of(&works, LIBRARY + 3), None);
    }

    #[test]
    fn compilations_never_link() {
        let mut both =
            voted(node("fr", LIBRARY + 3, "Emma ; Persuasion"), &[("emma", 4)]);
        both.links.compilation = true;
        let mut omnibus = voted(node("de", 13, "Emma / Persuasion"), &[("emma", 4)]);
        omnibus.links.compilation = true;
        let works = unified(&[node("en", 10, "Emma"), both, omnibus]);
        assert!(works.works.is_empty());
    }

    #[test]
    fn same_language_duplicates_never_merge() {
        let nodes = [
            item(node("en", 20, "Emma"), 5),
            item(node("en", 21, "Emma"), 5),
            node("en", 10, "Persuasion"),
            voted(node("de", LIBRARY + 4, "Überredung"), &[("persuasion", 1)]),
            voted(node("de", LIBRARY + 5, "Überredung"), &[("persuasion", 1)]),
        ];
        let (works, stats) = unify(&nodes, &[], &HashMap::new());
        assert!(works.works.is_empty());
        assert_eq!(stats.ambiguous, 1);
        assert_eq!(stats.occupied, 2);
    }

    #[test]
    fn conflicting_evidence_refuses() {
        let nodes = [
            item(node("en", 10, "Emma"), 1),
            item(node("en", 11, "Persuasion"), 2),
            node("fr", 16, "Emma"),
            item(voted(node("de", LIBRARY + 6, "Emma"), &[("emma", 1)]), 2),
            voted(node("es", LIBRARY + 10, "Emma"), &[("emma", 1)]),
        ];
        let (works, stats) = unify(&nodes, &[], &HashMap::new());
        assert!(works.works.is_empty());
        assert_eq!(stats.wikidata_conflicts, 1);
        assert_eq!(stats.ambiguous, 1);
    }

    fn volume(mut node: Node, series: &str, position: u16) -> Node {
        node.series = series.to_string();
        node.position = position;
        node
    }

    #[test]
    fn translated_series_align_by_shared_volume() {
        let nodes = [
            volume(node("en", 40, "The Night Garden"), "night garden", 1),
            volume(node("en", 41, "The Moon Gate"), "night garden", 2),
            volume(node("en", 42, "The Glass Tower"), "night garden", 3),
            volume(node("de", LIBRARY + 40, "Der Nachtgarten"), "nachtgarten", 1),
            volume(node("de", 41, "Das Mondtor"), "nachtgarten", 2),
            volume(node("de", LIBRARY + 42, "Der Glasturm"), "nachtgarten", 3),
            volume(node("fr", 41, "La porte de lune"), "jardin de nuit", 1),
            volume(node("fr", LIBRARY + 62, "La tour de verre"), "jardin de nuit", 2),
        ];
        let (works, stats) = unify(&nodes, &[], &HashMap::new());
        assert_eq!(group_of(&works, LIBRARY + 40), Some(40));
        assert_eq!(group_of(&works, LIBRARY + 42), Some(42));
        assert_eq!(group_of(&works, LIBRARY + 62), None);
        assert_eq!(stats.series, 2);
    }

    #[test]
    fn same_name_on_one_work_is_one_author() {
        let mut english = node("en", 70, "The Night Garden");
        english.authors = vec![(5, "ada lane".to_string())];
        let mut german = node("de", 70, "Der Nachtgarten");
        german.authors = vec![(LIBRARY + 9, "ada lane".to_string())];
        let mut other = node("de", 71, "Der Glasturm");
        other.authors = vec![(6, "ada lane".to_string())];
        let works = unified(&[english, german, other]);
        assert_eq!(works.authors, [(LIBRARY + 9, 5)]);
    }

    #[test]
    fn namesakes_with_items_of_their_own_stay_apart() {
        let mut english = node("en", 70, "The Night Garden");
        english.authors = vec![(5, "ada lane".to_string())];
        let mut german = node("de", 70, "Der Nachtgarten");
        german.authors = vec![(6, "ada lane".to_string())];
        let nodes = [english, german];
        let aliases = |born: [u32; 2]| {
            let items = ["wikidata:Q1", "wikidata:Q2"].map(str::to_string);
            let identities = [5, 6].into_iter().zip(items.into_iter().zip(born));
            unify(&nodes, &[], &identities.collect()).0.authors
        };
        assert!(aliases([1940, 1946]).is_empty());
        assert!(aliases([1940, 0]).is_empty());
        assert_eq!(aliases([1940, 1940]), [(6, 5)]);
    }

    #[test]
    fn one_work_proposing_from_several_languages_joins() {
        let mut nodes = vec![];
        for (language, title) in
            [("en", "Stone Keeper"), ("fr", "Gardien"), ("de", "Hüterin")]
        {
            nodes.push(volume(node(language, 80, title), "amulet", 1));
            nodes.push(volume(node(language, 81, title), "amulet", 2));
        }
        nodes.push(volume(node("sv", 81, "Molnsökarna"), "amulet", 2));
        nodes.push(volume(node("sv", LIBRARY + 80, "Stenväktaren"), "amulet", 1));
        let (works, stats) = unify(&nodes, &[], &HashMap::new());
        assert_eq!(group_of(&works, LIBRARY + 80), Some(80));
        assert_eq!(stats.occupied, 0);
    }
}
