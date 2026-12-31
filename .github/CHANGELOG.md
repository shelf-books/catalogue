# Changelog

What changed in the [catalogue releases](https://github.com/shelf-books/catalogue/releases)
for the website, the app and everyone else who uses the data. A release is named after the
day of its build.

## Unreleased

- Series no longer hold books that only share a publisher's series in another language:
  Carrie and Mr. Mercedes left The Dark Tower, Windhaven and Fire & Blood A Song of Ice
  and Fire. Of two books with one number in a series, the one most languages have there
  keeps it: The Way of Kings is the first of The Stormlight Archive again, not the fourth.
- Many books listed twice are one again, like 1984 or Crime and Punishment where two
  publishers numbered them differently.
- Omnibuses are named after all their books, not after the first one.
- Titles have their accents back where the libraries know them, like Çılgın akşamlar instead
  of Cilgin Aksamlar.
- Pride and Prejudice is no longer called "Lit for Little Hands", and Crime and Punishment
  not "Large Print": books titled like a series lose such subtitles too.
- Machine translations are made by Hy-MT3 instead of NLLB, whose licence forbids commercial
  use. 322,000 more descriptions are translated, for 243,000 books.

## 2026-12-31

- The catalogue holds 23.6 million editions of 22.2 million books, 1.8 million books more
  than the last release.
- Authors are no longer named twice on one book, like Michael Madigan and Michael T.
  Madigan.
- About 50,000 books that were dated later than their own editions have the right year.
- Books in Cyrillic, Arabic, Chinese and other scripts are no longer listed as German,
  English or French ones, and titles lose leftover markup like `<br/>` and `&prime;`.
- Many Chinese, Korean, Greek and other books known only by a title in Latin letters have
  their real one, from the libraries.
- Books lose a subtitle that only few of their editions have, like the Spanish one of Steve
  Jobs. Some well-known ones still have a wrong one, like Pride and Prejudice.
- All books can be downloaded as JSON Lines, in the releases named `export-<date>`. The
  [fields](https://github.com/shelf-books/catalogue/blob/main/docs/format.md#json-export)
  are documented.
- Most of the new books are ones Open Library has but nobody there has read yet: those of
  trade publishers with an ISBN and at least 48 pages, from every year and without a cover
  too.
- Editions have their number of pages, from Open Library and the library records.
- Books keep the series of their author if Open Library names one of the publisher first.
- Books whose titles differ in one similar word are no longer joined, like The Elements of
  Deductive Logic and of Inductive Logic, or Principles of Macroeconomics and of
  Microeconomics.

## 2026-12-30

- The catalogue holds 21.6 million editions, 1.8 million more than the last release, and
  every language has grown.
- New sources: publications of the Catalan government, most with a description, and Latvian
  books from the union catalogue of Latvia's libraries.
- New source: the libraries of Piedmont, with about 200,000 Italian books that no other
  library here has.
- New sources: the list of books printed in Hong Kong, with about 47,000 new books, most of
  them Chinese and from 2017 or later, and the libraries of Montreal, with about 28,000
  French ones.
- New source: Melinda, the union catalogue of Finland's libraries, most of its new books
  in Russian, Finnish, English and Swedish.
- About 300,000 books are new from sources already in use, most of them in English. The
  Library of Congress and the national libraries of Sweden, Finland, Norway, Austria, Poland
  and Spain now also give their books in foreign languages, and Columbia all of its
  catalogue instead of a hundredth.
- More than 10,000 French books have their readers and ratings back, and many Italian ones.
  They were listed under a copy in Open Library that hardly anyone reads.
- Popes and kings keep their number: John Paul II was one author with John Paul I in
  many library records.
- Chinese and Japanese titles from American libraries are no longer split into words, so
  `中国 法制史` is `中国法制史`.
- New source: Crossref, the registry of DOIs, with about 190,000 new books of science
  publishers up to this year, half of them in English.
- Series whose volumes are named like the series, such as long manga, no longer end at
  volume 40. The later volumes were taken for copies of one book.
- About 7,000 German books have their author back instead of `Prof`.
- Subject lists, tables of contents and notes of catalogues are no longer shown as
  descriptions, most of them in Arabic, English and Norwegian.
- Japanese names followed by their Latin spelling belong to the same author as without it.
- Books without a title and years of death in the childhood of an author are left out.
- About 126,000 British editions name their publisher instead of another company or the
  address of a warehouse, and `Cambridge UniversityPress` is written with its spaces.
- Placeholders like `s.n.` or `publisher not identified` are no publishers.
- *The Art of War* is by Sun Tzu again instead of 孙武, and about 400 Dutch books have their
  author back instead of `Drs`.
- Descriptions no longer show codes like `&rsquo;`, nor Portuguese titles their old price.
- Authors of one name who are different people, like the two Robin Cooks, stay apart.
- Books without an author are listed if they are stories, have a description or have
  readers, and no other book has their title.
- Volumes of Japanese manga have their number again, and about 16,000 books from Taiwan
  form series instead of ending in `(第3冊)`.
- About 3,500 volumes from Taiwan, most of them the second half `(下冊)` of a novel, are
  listed again. They were taken for copies of the first, or of another second half.
- About 4,000 Japanese publishers lose the note `(発売)` that says they sell the book.
- About 15,000 books listed twice, with a short and a long title, are one if they share
  their author and ISBN.
- About 6,000 notes that say nothing about their book, like `With reference to India.` or
  `First published in 2002`, are no longer shown as descriptions.
- Two manga of one name, like the two `風光る`, are both series with numbered volumes.
- John Green, Plato and Christina Lauren are no longer spelled `John Gréen`, `Plató` and
  `Christina Laurén`, and the OECD is not `Oecd`.
- Library books go to the most read author of a name who was alive when they were printed,
  so William Gibson, born in 1948, has no book of 1883.
- About 1,800 authors listed twice are one again, like Nikolai Gogol and Jorge Amado.
- Publishers lose the quotes around their name, so `"Nauka"` and `Nauka` are one.
- Books titled only `Tome 1` have the name of their series.
- `Praca Zbiorowa`, `Vários`, `Not Available` and other placeholders are no authors.
- Volumes named like their series, or in libraries with the ISBNs of the whole set, are
  listed again, like *Prelude to Foundation* in French and *God Emperor of Dune* in Turkish.
- Translations belong to the book their library names as the original, so Czech volumes of
  the Famous Five are no longer filed under the first one.
- Books of one name by different authors stay apart, like *The Art of War* by Machiavelli
  and by Sun Tzu. One wrong ISBN was enough to make them one.
- About 2,800 titles, most of them German, end before the advertising behind them, so
  `Crimson River | Die Edens 5 |` is `Crimson River`.
- About 59,000 Arabic books name their author as `خالد فهمي` instead of `فهمي، خالد`.

## 2026-12-27

- New sources: the libraries of Rome, Madrid's special libraries, and from Greece the
  university textbooks of Eudoxus and five public libraries.
- Unrelated books of two languages are no longer shown as one. More than 15,000 library
  books shared their number with another book, so *Atomic Habits* had a Chinese textbook on
  banking as its Chinese edition.
- Security: records of every source are fuzzed, CodeQL and Semgrep check every change, and
  there is a
  [security policy](https://github.com/shelf-books/catalogue/blob/main/.github/SECURITY.md).

## 2026-12-26

- About 50,000 more descriptions, most of them in Norwegian, Polish, Italian and Danish. They
  were mistaken for comments of readers.
- Polish books are joined with their originals again and have their readers back.
- Broken translations of descriptions are left out.

## 2026-12-24

- New sources: the libraries of Princeton and Michigan, HathiTrust, Seattle Public Library,
  DOAB, the Federal University of Goiás, more of Taiwan and the Polish ISBN agency.
- `books.bin` holds the themes of books, as tags after the ordinary ones.
- The app catalogues include the corrections made on [shlf.bid](https://shlf.bid/edit).
- Hindi titles in Latin letters are written in Devanagari.
- Fewer wrong years for authors and editions.

## 2026-12-23

- New source: the Czech union catalogue. The union catalogues now add books in every language.
- The records of the Lithuanian national library are gone, because their licence forbids
  commercial use. Lithuanian books come from the union catalogues instead.
- Titles no longer end with the name of their series, and more prices are read.
- Core packs of the app have descriptions again.

## Earlier

`books.bin` replaced separate files per language on 2026-12-15. The
[commits](https://github.com/shelf-books/catalogue/commits/main) list every change since.
