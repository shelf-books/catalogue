// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const FILE: &str = "statistics.json";
const MIN_COMPARED: usize = 500;
const KEPT_PERCENT: usize = 80;

/// What the app catalogue of a language holds.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Counts {
    pub books: usize,
    pub descriptions: usize,
    pub themed: usize,
}

pub type Languages = BTreeMap<String, Counts>;

fn losses(now: &Languages, before: &Languages) -> Vec<String> {
    let mut losses = Vec::new();
    for (code, old) in before {
        let new = now.get(code).copied().unwrap_or_default();
        for (name, new, old) in [
            ("books", new.books, old.books),
            ("descriptions", new.descriptions, old.descriptions),
            ("themed books", new.themed, old.themed),
        ] {
            if old >= MIN_COMPARED && new * 100 < old * KEPT_PERCENT {
                losses.push(format!("{code}: {new} {name}, {old} before"));
            }
        }
    }
    losses
}

/// Writes the counts beside the catalogues and stops a release that has no themes, or far
/// less of anything than the release whose counts are in `earlier`.
pub fn check(now: &Languages, output: &Path, earlier: &Path) {
    let text = serde_json::to_string_pretty(now).expect("serialize statistics") + "\n";
    std::fs::write(output.join(FILE), &text).expect("write statistics");
    eprint!("{text}");
    assert!(now.values().any(|counts| counts.themed > 0), "no book has a theme");
    let Ok(before) = std::fs::read(earlier.join(FILE)) else {
        eprintln!("no earlier {FILE} to compare with");
        return;
    };
    let before = serde_json::from_slice(&before).expect("parse earlier statistics");
    let losses = losses(now, &before);
    assert!(losses.is_empty(), "lost since the last release: {losses:?}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_large_losses_stop_a_release() {
        let languages = |descriptions, themed| {
            let counts = Counts { books: 9000, descriptions, themed };
            Languages::from([("de".to_string(), counts)])
        };
        let before = languages(4000, 300);
        assert!(losses(&languages(3300, 0), &before).is_empty());
        assert_eq!(
            losses(&languages(2400, 300), &before),
            ["de: 2400 descriptions, 4000 before"]
        );
        assert_eq!(losses(&Languages::new(), &before).len(), 2);
    }
}
