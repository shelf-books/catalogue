// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use books::Books;
use books::search::Query;
use std::path::Path;
use std::time::Instant;

#[test]
fn a_published_release_is_read_and_searched() {
    let Ok(directory) = std::env::var("BOOKS_RELEASE") else {
        return;
    };
    let started = Instant::now();
    let books = Books::open(Path::new(&directory)).expect("release");
    println!("open {:?}", started.elapsed());
    assert!(books.editions().len() > 1000);
    for query in ["dune", "harry potter stone", "tolkien", "der prozess", "1984"] {
        let started = Instant::now();
        let hits = Query::new(&books, query).search(20, |_, _| true);
        let first = books.card(books.edition(hits[0].edition)).title;
        println!("{query}: {first} in {:?}", started.elapsed());
    }

    for title in ["Der Vorleser", "Cien años de soledad", "The Little Prince"] {
        let hits = Query::new(&books, title).search(1, |_, _| true);
        assert_eq!(books.card(books.edition(hits[0].edition)).title, title);
    }
}
