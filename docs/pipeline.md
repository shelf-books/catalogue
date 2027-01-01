# Pipeline

Every build starts from the book sources alone: no build depends on an earlier one.

```
one job per source:  download  ->  extract (normalized records, .records.gz)
build job:           Open Library dumps + extracts + Wikidata + Gutenberg
                       ->  per language: candidates, selection        (sources.rs)
                       ->  languages linked into one book layer        (books.rs, unify.rs)
                       ->  authors joined, translations added          (authors.rs, translations.rs)
                       ->  books.bin in parts of 256 MiB               (write.rs)
                       ->  edits of shlf.bid, app catalogues           (edits.rs, app.rs)
```

## Sources

Sources with a fetchable origin are downloaded from it. Static sources, the ones that cannot
be fetched again (harvests, crawls, old dumps, origins that block automated downloads), are
served from <https://dl.shlf.bid/sources/>, which redirects to the release
[`sources`](https://github.com/shelf-books/catalogue/releases/tag/sources), so that release must
stay. Files over 256 MiB are stored there as `<file>.000`, `<file>.001`, …, listed in
`SHA256SUMS`; `extract.sh` joins them.

| Source | Extract | Licence | Origin |
| --- | --- | --- | --- |
| Open Library | read directly | CC0 | openlibrary.org/data |
| Wikidata | read directly | CC0 | static (QLever query TSVs) |
| Project Gutenberg | read directly | public domain | static (mirror of gutenberg.org feeds) |
| DNB Germany | `dnb` | CC0 | data.dnb.de |
| ERB Estonia | `erb` | CC0 | data.digar.ee |
| BnF France | `bnf` | Licence Ouverte | transfert.bnf.fr (`scripts/bnf.py`) |
| LIBRIS Sweden | `libris` | CC0 | libris.kb.se |
| BN Poland | `bnp` | CC0 | data.bn.org.pl |
| NKP Czech Republic | `nkp` | CC0 | aleph.nkp.cz |
| Czech union catalogue (SKC) | `skc` | CC0 | aleph.nkp.cz |
| NLK Korea | `nlk` | KOGL type 1 | lod.nl.go.kr |
| Fennica Finland | `fennica` | CC0 | static (Cloudflare challenge) |
| BNB UK | `bnb` | CC0 | static (2018) |
| BNE Spain | `bne` | CC0 | static |
| CiNii Books Japan (NACSIS-CAT, NII) | `cinii` | CC BY 4.0 | static (crawl) |
| NDL Japan | `ndl` | NDL Public Data License 1.0 | static |
| LNB Latvia | `lnb` | CC0 | static |
| BNP Portugal | `bn_pt` | CC0 | static (blocks GitHub's servers) |
| Library of Congress | `loc` | public domain | static (2016) |
| NCL Taiwan | `ncl` | Open Government Data License 1.0 | static (crawl) |
| KB Netherlands | `nbt` | ODC-By 1.0 | data.bibliotheken.nl |
| BAnQ Quebec | `banq` | CC BY 4.0 | donneesquebec.ca |
| Swiss Book | `swiss` | Open use (opendata.swiss) | static (OAI-PMH harvest) |
| B3Kat Germany | `b3kat` | CC0 | bib-bvb.de |
| K10plus Germany | `k10plus` | CC0 | swblod.bsz-bw.de |
| Yale University Library | `yale` | CC0, WorldCat parts ODC-By 1.0 (OCLC) | metadata.library.yale.edu |
| hbz North Rhine-Westphalia (lobid) | `hbz` | CC0 | lobid.org |
| Harvard Library | `harvard` | CC0 | static (2022) |
| Columbia University Libraries | `columbia` | CC0 | lito.cul.columbia.edu |
| Hungarian National Museum library | `hnm` | CC0 | static (OAI-PMH harvest) |
| Norwegian national bibliography (Nasjonalbiblioteket via Sikt) | `nb` | NLOD 2.0 | static (OAI-PMH harvest) |
| ÖNB Austria | `onb` | CC0 | static (OAI-PMH harvest) |
| Princeton University Library | `princeton` | CC0 | lib-jobs.princeton.edu (2023) |
| University of Michigan Library | `michigan` | CC0 | archive.org (2010) |
| HathiTrust | `hathi` | CC0 for its own share, others may have limits | hathitrust.org (Hathifiles) |
| Seattle Public Library | `seattle` | public domain | data.seattle.gov |
| DOAB open access books | `doab` | CC0 | directory.doabooks.org |
| UFG, Federal University of Goiás, Brazil | `ufg` | CC BY | dados.ufg.br (2023) |
| National Central Library and union catalogue, Taiwan | `taiwan` | Open Government Data License 1.0 | data.gov.tw (7502, 27311) |
| Polish ISBN agency (e-ISBN) | `eisbn` | open data portal dane.gov.pl, licence not stated | static (API harvest) |
| Biblioteche di Roma | `rome` | CC BY | dati.comune.roma.it (2021) |
| Greek university textbooks (Eudoxus) and the public libraries of Drama, Kilkis, Pyrgos, Molaoi and Areopoli | `greek` | CC BY 4.0 | static (data.gov.gr blocks GitHub's servers) |
| Special libraries of Madrid | `madrid` | CC BY 4.0 | datos.madrid.es |
| Generalitat de Catalunya. Entitat Autònoma del Diari Oficial i de Publicacions | `gencat` | [Llicència oberta d'ús d'informació - Catalunya](https://administraciodigital.gencat.cat/ca/dades/dades-obertes/informacio-practica/llicencies/): name the source and its date, no sublicensing | analisi.transparenciacatalunya.cat (`38wg-dg8h`, `tajd-qtp8`) |
| Latvian union catalogue (VBK), books LNB lacks | `vbk` | CC0 | static (API harvest, `scripts/vbk.sh`) |
| Libraries of Piedmont (Polo SBN TO0) | `piedmont` | CC BY 4.0 | static (blocks GitHub's servers), yearly on dati.gov.it as "SBN TO0" |
| A Catalogue of Books Printed in Hong Kong, by the Hong Kong Public Libraries of the Government of the Hong Kong Special Administrative Region | `hongkong` | [terms of DATA.GOV.HK](https://data.gov.hk/en/terms-and-conditions): free, name the source and its owner | data.gov.hk, quarterly since 2017 |
| Bibliothèques de Montréal | `montreal` | CC BY 4.0 | donnees.montreal.ca, February 2023 |
| Crossref, books with a DOI | `crossref` | facts, no rights claimed, abstracts left out | static (API harvest, `scripts/crossref.sh`) |
| Melinda, union catalogue of Finland's libraries | `melinda` | CC0 | static (OAI-PMH harvest, set `monographic`) |
| Inventaire | `inventaire` | CC0 | dumps.inventaire.io |

### Files in dl.shlf.bid/sources

| Files | Source |
| --- | --- |
| `20220215_001.bib.xml.gz` … `_067` | Harvard |
| `onb.xml.gz.part00`, `.part01` | ÖNB |
| `BNBLODBooks_201805_nt.zip` | BNB |
| `BooksAll.2016.part01.utf8.gz` … `part43` | Library of Congress |
| `cinii.jsonl.zst.part00` | CiNii |
| `bne-monomodernas.mrc.zst.part00`, `bne-persona.mrc.zst.part00`, `bne-recelectronicos.mrc.zst.part00` | BNE |
| `Fennica-bib-<date>.zip` | Fennica |
| `norbok.xml.gz`, `hnm.xml.gz`, `ndl.jsonl.gz`, `ncl.jsonl` | Norway, Hungary, NDL, Taiwan |
| `eisbn.xml.gz` | Polish ISBN agency, made with `scripts/marcxml.py` |
| `greek.xml.gz` | data.gov.gr (`books-eudoxus`, `katalogos-tekmirion-dramalibrary`, `katalogos-tekmirion-vivliothikis`, `vivliografikos-katalogos-dimosias-kentrikis-vivliothikis-pyrgoy`, `katalogos-tekmirion-dimosias-roymaneioy-vivliothikis-molaon`, `katalogos-tekmirion-dimosias-vivliothikis-areopolis`), made with `scripts/marcxml.py` |
| `piedmont.xml.gz` | Libraries of Piedmont, made with `scripts/marcxml.py` |
| `swissbook.xml.gz` | Swiss Book, made with `scripts/oai.py` |
| `vbk.xml.gz` | Latvian union catalogue, made with `scripts/vbk.sh` |
| `crossref.jsonl.gz` | Crossref, made with `scripts/crossref.sh` |
| `melinda.xml.gz` | Melinda, format `melinda_marc`, as `scripts/oai.py` makes it |
| `lnb-bk_*.xml.zst.part00` (4 files) | Latvia |
| `catalogo.marcxchange.zip` | BNP Portugal |
| `gutenberg.rdf.gz`, `wikidata.tar.gz` | Gutenberg, Wikidata |
| `translations.tar.gz` | machine translations of descriptions, bios and titles |
| `SHA256SUMS` | checksums of all of them |

Machine translations are in `translations.tar.gz`, one file per kind and language. A text must
stay in it: books.bin only has the translations this archive holds.


### Extracts

`catalogue extract` parses a dump once and writes its records as gzip JSON lines, one
`Record` (`libraries.rs`) per line: ids, titles, authors, ISBNs, languages, series, page
counts, descriptions, subjects. An extract is a small fraction of its dump, so the build job holds
every library next to the Open Library dumps. When the build loads an extract it keeps the
records of the library names it is given.

Sources without MARC records are converted to MARCXML first (`scripts/marcxml.py`), so one
parser reads them all.

The union catalogues (`b3kat`, `k10plus`, `harvard`, `columbia`, `yale`, `skc`), `hbz`, and
the sources from `princeton` to `melinda` in the table above mostly repeat the other
libraries. They are loaded last, one after the other, and only add records with an ISBN that
no library before them has. The 16 `SHARED_LANGUAGES`, which have no large library of their
own, take every record of the first five but `yale`. The prices of records that are left out
are kept by ISBN and fill the editions that have none.

`loc`, `libris`, `fennica`, `nb`, `onb`, `bnp` and `bne` come first in their own languages.
Their books in all other languages are added last, like those of the union catalogues.

## Selecting books per language

`sources.rs` builds each catalogue language on its own, `--parallel` of them at once, so
only those languages' libraries and books are in memory.

1. **Books.** Open Library works with their editions, readers, ratings and covers, extended
   by library records: records matched by ISBN or title and author join their work, the
   others become library-only works. Non-fiction counts like fiction. Theses, conference
   papers, reports, school material and the books of essay mills only join known works. An
   Open Library work too little read to be listed is listed once a library has a book of its
   own by the same writer. A library book without an author is a book of its own if it is a
   story or has a description, an Open Library work if it has a subject and three readers.
   Union catalogues that add a language have to name an author.
2. **Candidates** (`catalog.rs`). Per language the works with an edition, title or
   description in it, scored by readers, ratings, editions and library records.
   Books first printed from 1970 to 2007 are listed without any reader if they have an ISBN,
   a cover and a publisher who neither prints on demand nor for the author. From 2008 on
   most unread works are self-published or reprints on demand. Books of any year are listed
   without a reader or cover if one edition has an ISBN, 48 or more pages and such a
   publisher that is no office, university or association either, unless it is a press.
   A title in Latin letters does not count if the language has its own (`Hai gang de deng`).
   The title of a library in the right script replaces one like that.
3. **Titles.** The title of the language's editions, else a Wikidata label, else the
   original; the original goes into the alternate title. The label also replaces a title that
   is untranslated, romanised, without its accents, followed by a number, on a single edition,
   or the label of another work of the author. Remarks about the edition, its format, its
   series in brackets and credits like `Tr. by …` are cut off. The contents of an omnibus
   in brackets become the subtitle, or the title of one only called `Novels` or `Plays`,
   and it is not named after one of them. A later volume named like its series takes its
   subtitle, if another book of the author states that series.
   Cartons and displays for bookshops are no books, and credits like `/ hrsg. von …` or
   labels like `Band 30` no titles. A trilogy or omnibus in one volume is a book once five
   people have read it.
   A title without its accents gets those that a quarter of its editions have.
   A subtitle is kept if a tenth of the editions have it, a quarter from 100 editions on,
   and it does not name an edition (`Large Print`).
4. **Duplicates** (`duplicates.rs`). Works merge into the best known one when their titles are
   alike, ignoring case, accents, articles, `&`, word order, edition words and, in long
   titles, a typo, which never changes the first letter of a word, and when they share an
   ISBN or an author. Their volume numbers must not differ, unless the title is the same
   without typos and one number is that of a publisher's series (three or more authors),
   or both are of one series and year. A numbered volume joins an unnumbered copy if it
   is the first of its series or not named like it. Titles that three numbers of one
   series share stay apart.
   A shortened title joins the long one if the author and most ISBNs are the same.
   Japanese and Chinese books need the ISBN. The merged ids become aliases, their printings
   stay, so does their series where the kept work has none, and the works also merge in the
   other languages that have both. Books with one title up to the colon stay apart when
   their subtitles or numbers differ, like the volumes of `The Mediator`. A work too little
   known to be listed gives its id and ISBNs to the listed book with its author and title.
   A book without an author is left out if another one has its title.
5. **Series** (`release.rs`). Series from Open Library, libraries and Wikidata, with their
   volume numbers. A volume number above 40 is only taken where the book is named like its
   series, up to 400, as publisher's series have high numbers too. Imprints, box sets and
   generic names are no series. A record may state several. One that several books state,
   most of them by one author, is the author's and wins over the others, which are mostly
   the publisher's. Without one, the first counts. The volumes of an Open Library series
   take its number and the name most of them have. `Harbour`, `The
   Harbour series` and `A Harbour mystery` are one series. Of two names stated equally often
   the one more books of the author state wins, and a series that fewer than one in fifty
   editions of a book state is left out.
   A title like `Harbour 5: The Storm` gives series and number if the author has that
   series and the number is free. Volumes without a number fill a gap if exactly as many are
   missing and their years fit. Titles lose the name of a series of three or more books:
   `Fox Runner - Der Ruf des Falken` is `Der Ruf des Falken`.
6. **Descriptions.** In the language from Open Library, libraries or Gutenberg, else a machine
   translation. Subject lists, tables of contents and notes of catalogues are none.
7. **Extras and people.** Identifiers, editions with page counts and publishers written one
   way per book,
   contributors, translators, original titles, and author records with bios and authority
   ids. Books without an ISBN list their Open Library editions by year and publisher.

## Tags

`src/tags.json` holds the tags with their labels, the subject words they match in several
languages and the themes. `tags::confident_tags` weighs for each book:

- its subjects, as BISAC paths or word by word;
- its classes: Dewey, UDC and Library of Congress numbers name the topic of non-fiction,
  Dewey literature numbers poetry, drama and, unless a subject says otherwise, fiction;
- its themes, where neither names a genre or topic: each theme has a `story` tag for
  fiction (vampires → paranormal) and a `topic` tag for the rest (genetics → science).

Books without tags take the one most books of their author share.

## Linking languages

The languages are joined into one book layer (`unify.rs`), in this order:

1. the same Open Library work id,
2. the same Wikidata item,
3. votes of title, author and original title,
4. library records naming the same original,
5. aligned series volumes.

A link is refused when it would put two works of one language into one book or when
Wikidata items disagree. Then series are numbered across languages (`books.rs`): a series
takes the volumes of other languages whose numbering agrees, and is named as most of its
volumes are named in the language. A book takes a series only another language states if
at least half of its numbers are filled, or two languages give the book that number, and
if more of its volumes agree with the language's own list than differ: others are the
publisher's. A volume listed apart joins the series of the same name and author. Of two
volumes with one number, the one more languages count so keeps it. A book has one year in
every language: the one most languages give, else the earliest. In a language it is that
of the second oldest edition if
at least two editions, and a quarter of those with a year, are older than the book.

A person is credited once per book: `Mara J. Vell` is dropped beside `Mara Vell`. A book
whose title is in a foreign script is not listed in a language written in Latin letters.

`authors.rs` joins library author numbers into the Open Library author of the same full
name when their life dates and authority ids agree, and two Open Library authors who share
an authority id or the year of birth. Names of one word never join, nor do
authors with different Wikidata items unless both were born in the same year.

## Ids

Ids are derived from the source records, so they stay the same from build to build and
match the ids of Shelf's old builder:

| What | Id |
| --- | --- |
| Open Library work | the number of `OL<n>W`, redirects followed |
| Open Library author | the number of `OL<n>A`, redirects followed |
| Library record | its source range (`ID_RANGES`) + its record number, else a hash of it |
| Library-only work | `synthetic(record id)`: 1,000,000,000 + id, or 500,000,000 + offset for the extended range |
| Library author | its source range + a hash of the name key |
| Book (one work in many languages) | the smallest Open Library id of its works, else the smallest library id |

Merged and redirected ids stay in `ids` and `author_ids` of books.bin, as do the ids every
library record of a book would have on its own, so old links keep working.

The ids of libraries without a range of their own are hashes from one pool, so two books can
get the same one. The later book takes the next free id, and languages are only linked
by the ids of Open Library.

## App catalogues

Themes are the tags after the ordinary ones in the tag table of each language, with the
category `theme`. The record of a book lists the numbers of its themes; the lists of books
per tag hold them like every other tag, so the API of shlf.bid shows and filters by them.

`statistics.json` counts the books, descriptions and books with themes of each language. A
release without themes, or with less than 80 % of what the last one had, fails
(`statistics.rs`). A language that is meant to shrink is exempted when starting the build:
`scripts/homeserver.sh start <run id> lt ru`.

`catalogue app` turns a books.bin into the files phones download (`app.rs`). Per language:

1. **Filter.** Companions (study guides, box sets) are left out. Of the rest a language keeps
   its most popular 62 % of editions, and all of them up to 20,000. About 4.1 of 6.5 million
   editions remain.
2. **Core.** The most popular editions, as many as fit an allowance of
   √(editions ÷ 100,000) MB, between 1 and 4 MB, with their descriptions: 4 MB and 15,000
   books for English, 3 MB and 28,000 books for German, 1 MB and about 8,000 books for small
   languages. The app ships with the cores of all languages, together about 50 MB.
3. **Genre packs.** Every kept edition, the core ones too, in full. The app shows the copy
   of an installed pack over the one in the core. A book goes into the pack of its
   tags (`tags::pack_slug`):

   | Pack | Books |
   | --- | --- |
   | `kids`, `young-adult` | by audience |
   | `fantasy`, `scifi`, `mystery`, `romance` | by genre |
   | `comics`, `poetry` | graphic novels; poetry and drama |
   | `history` | history and biography |
   | `science` | science, technology, mathematics, nature, health |
   | `society` | society, politics, economics, business, law, education, psychology, philosophy, religion, self-help |
   | `arts` | art, music, cooking, travel, sports, language, reference, literary criticism, humor |
   | `nonfiction` | other nonfiction |
   | `general` | other fiction |
   | `other` | books without tags |

   A pack under 2 MB joins its parent (`comics`, `poetry`, `other` → `general`; `history`,
   `science`, `society`, `arts` → `nonfiction`), at last `general`. Where all of a
   language's books take less than 1 MB, they all go into the core and no pack is written.
4. **Ranks.** Readers, ratings and popularity of every kept edition, the search terms
   that more than one book has, and the old ids that lead to its works. Popularity is stored
   as a score up to 2,000 with three digits; the app takes its logarithm, which gives back
   the 0–1 of `books.bin`. Of the old ids only those are kept that the ranks of a release
   apps still use list (`<earlier ranks dir>`), as no phone holds another: all ids of merged
   library records would take 200 MB. The app ships with the ranks too, about 40 MB.
5. **Manifest.** `manifest.json` (format 2) lists every file with language, pack, release,
   size, SHA-256 and URL.

There is no limit on file size.

## Edits of shlf.bid

`edits.rs` applies the corrections made on shlf.bid (`https://dl.shlf.bid/edits/edits.jsonl`,
fetched by `build.sh`) before the app catalogues are written:

- books: title, authors, year, summary, series and position, removed covers, merges
- editions: wrong ISBNs
- authors: name, year of birth, merges
- series: name

A merged book leads to the other one, which gets its ISBNs. `books.bin` stays without edits:
the site lays them over it itself, and stops exporting those that `books.bin` already shows,
so the next build would lose them.

Not applied: uploaded covers and facts such as awards, which the packs have no place for, and
books added on the site, whose ids from 4,000,000,000 on are above the app's limit of 2³¹.

## Not yet done

Crawls exported by shlf.bid are not applied when the app catalogues are written.
