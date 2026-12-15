# Pipeline

Every build starts from the book sources alone: no build depends on an earlier one.

```
one job per source:  dump (streamed)  ->  extract (normalized records, zstd)
build job:           extracts + machine translations  ->  books.bin
```

Sources with a fetchable origin are streamed from it. Static sources, the ones that cannot
be fetched again (harvests, crawls, old dumps), are served from `dl.shlf.bid`.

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

## Sources

| Source | Licence | Origin |
| --- | --- | --- |
| Open Library | CC0 | openlibrary.org/data |
| Wikidata | CC0 | QLever queries, static TSVs |
| Project Gutenberg | public domain | gutenberg.org feeds |
| DNB Germany | CC0 | data.dnb.de |
| ERB Estonia | CC0 | data.digar.ee |
| BnF France | Licence Ouverte | static |
| LIBRIS Sweden | CC0 | libris.kb.se |
| BN Poland | CC0 | data.bn.org.pl |
| NKP Czech Republic | CC0 | aleph.nkp.cz |
| NLK Korea | KOGL type 1 | lod.nl.go.kr |
| Fennica Finland | CC0 | static (Cloudflare challenge) |
| BNB UK | CC0 | static (2018) |
| BNE Spain | CC0 | static |
| CiNii Books Japan (NACSIS-CAT, NII) | CC BY 4.0 | static (crawl) |
| NDL Japan | NDL Public Data License 1.0 | static |
| LNB Latvia | CC0 | static |
| BNP Portugal | CC0 | opendata.bnportugal.gov.pt |
| Library of Congress | public domain | static (2016) |
| NCL Taiwan | Open Government Data License 1.0 | static |
| KB Netherlands | ODC-By 1.0 | data.bibliotheken.nl |
| BAnQ Quebec | CC BY 4.0 | donneesquebec.ca |
| Swiss Book | open | static (OAI-PMH harvest) |
| B3Kat Germany | CC0 | bib-bvb.de |
| K10plus Germany | CC0 | swblod.bsz-bw.de |
| Harvard Library | CC0 | static |
| Columbia University Libraries | CC0 | lito.cul.columbia.edu |
| Hungarian National Museum library | CC0 | static (OAI-PMH harvest) |
| Norwegian national bibliography (Nasjonalbiblioteket via Sikt) | NLOD 2.0 | static (OAI-PMH harvest) |
| ÖNB Austria | CC0 | static (OAI-PMH harvest) |
| LIBIS Lithuania (LNB) | CC BY-NC 4.0 | static |

## Port

From Shelf's `tooling/builder`, in this order:

1. Open Library: redirects, ratings and reading log, authors, editions, works, covers
2. Book selection, titles, descriptions, tags, series, popularity (`catalog.rs`, `tags.rs`)
3. Wikidata and Gutenberg (`enrichment.rs`)
4. Library records: MARC, linked data, CSV and JSON parsers (`marc.rs`, `linked.rs`,
   `libraries.rs`, `inventaire.rs`), union catalogues (`union.rs`)
5. Joining works across languages (`unify.rs`)
6. App catalogues from `books.bin`, the filter and the exports of shlf.bid

## Known data issues

Found by screening the database of 2026-12-13. The writer already fixes repeated
credits, repeated series volumes, impossible life dates and label-like translations;
these are left for the source port:

| Issue | Size | Where to fix |
| --- | --- | --- |
| One writer under several ids: an Open Library author and a library author with the same name (Agatha Christie, Shakespeare, Geronimo Stilton, Peter Tomasi / Peter J. Tomasi) | hundreds of popular authors | author matching in `unify.rs` |
| Pseudonyms merged into one person (Carolyn Keene carries Leslie McFarlane's bio) | rare, popular | author matching |
| Romanized titles in non-Latin languages (Telugu 85 %, Hindi 34 %, Hebrew 26 %, Japanese, Russian, Chinese) | 50,000 editions | prefer original-script titles; whether romanized-only books stay in those catalogues is a product decision |
| Romanized series names and alternate titles (Silsilat Hārī Butir, 48 zakonov vlasti) | hundreds | series and alternate selection |
| Imprints and box sets as series (ハリー・ポッター文庫), positions from title numbers (Hexe Lilli (Band 2) 21) | thousands | `release.rs` |
| Publishers and distributors as authors (Norton, Distributed By Kregel Carta) | hundreds | `normalized_name` |
| Bio language labels wrong (French Simenon bio marked English) | unknown | detect the bio language |
| Lost diacritics in source titles (Institucio n de la religio n, pequena) | about 100 | source repair or report upstream |
| Wrong titles for a language (Korean 해리 포터 시리즈 for book 1, Chinese 哈利波特 1) | popular books | title choice per language |
