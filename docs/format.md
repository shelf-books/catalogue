# books.bin

Format 3. Writer: `src/write.rs`. Reader: the `books` crate in `books/`, which the builder
shares its row types, tokenizer and mapping with. A reader refuses other formats.

## Files

The database comes as `books.bin.000`, `books.bin.001`, … of exactly 256 MiB each (the
last one shorter) and `books.json`, uploaded last:

| Field | Value |
| --- | --- |
| `format` | 3 |
| `release` | the label of the build |
| `size`, `sha256` | of the whole database |
| `parts` | the file names in order |
| `part_sha256` | the SHA-256 of each part |

The parts are cut without regard to what is in them, so `cat books.bin.* > books.bin`
gives the whole. Each is a whole number of memory pages: a server maps them one behind
the other into one reserved range and reads the database as one slice. Cloudflare caches
files up to 512 MB, so each part is cached on its own.
On Windows the reader maps only one file, so the parts have to be joined first.

## Memory

Nothing has to be unpacked or built: rows have a fixed width, lists are found by their
start, texts are found by binary search over sorted terms or hashes, and only `details` and
`people` records are compressed, each on its own. Opening the database costs about 1 MB of
heap. A lookup touches a few pages; what the kernel keeps of the mapping is page cache it
can drop under a memory limit.

## Layout

Little endian. `SHWB`, u32 version (3), u32 section count, then per section a
24 byte NUL padded name, u64 offset and u64 length. Sections start at multiples of 8. Most
are arrays of fixed-width rows: row `n` starts at `offset + n * row size`. A section
`x_starts` (u32) cuts another one into lists: list `n` is items `starts[n]` to
`starts[n + 1]`. A *varint* has 7 bits per byte, lowest first, the top bit set on all but the
last. A *text* is a varint length and UTF-8, *numbers* are a varint count and that many
varints, *texts* and *pairs* a varint count and that many (pairs of) texts.

**Numbers instead of ids.** An *edition* is a book in one language. Editions are numbered
from the most to the least popular (reader score relative to the most read book of their
language), so the first matches of any list are the best known ones. Editions of one book
form a *group*. Authors, credits (a name as printed), series, terms and tags have numbers of
their own. `ids` and `author_ids` lead from public ids to them.

| Section | Rows |
|---|---|
| `meta` | `key=value` lines: `format`, `month`, `languages` (codes in order) |
| `editions` | 44 bytes: u32 work id, group, offset in `cards`, series + 1, volume, cover, readers, ratings, f32 popularity 0–1, u16 year, u8 language, rating × 20, editions, cover source, 1 for companions (study guides, box sets), 0 |
| `cards` | per edition: title terms (numbers), how many belong to the main title, the same for the alternate title, subtitle terms, credits (numbers), varint count and one byte per tag, texts title, subtitle, alternate title |
| `groups`, `member_starts`/`members` | u32 unified work id; editions by language |
| `ids` | sorted u32 work id (unified, per language or old), u32 group |
| `isbns` | sorted u32 ISBN (digits 4–12 of the ISBN-13 starting with 978), u32 edition |
| `credit_authors`, `credit_starts`/`credits` | u32 author; name terms (numbers), name |
| `credit_hashes` | sorted u32 FNV-1a of the name's words joined by spaces, u32 credit |
| `credit_name_starts`/`credit_names` | per credit the terms (numbers) of its author's other names, which are in `postings` too |
| `foreign_title_starts`/`foreign_titles` | per group the terms (numbers) of its titles in languages that hold no edition, u32 max − 1 after each title. They are in `postings` and `title_hashes` of the group's most popular edition |
| `title_hashes` | sorted u32 FNV-1a of the words of a whole or main title without its leading article, u32 edition |
| `authors` | 32 bytes, one row more than authors: u32 number, credit, year born, year died, first item in `author_works`, 0, u64 bit set of languages |
| `author_works`, `author_ids` | groups, most read first; sorted u32 number or alias, u32 author |
| `people_starts`/`people` | zstd: texts language of the bio, bio; texts other names, identifiers; pairs language, translated bio |
| `series_starts`/`series`, `volume_starts`/`volumes` | name terms (numbers), name; u32 volume, u32 group |
| `details_starts`/`details` | zstd: u8 1 if the description is translated, its text, ISBNs (numbers), pairs language, machine title; then the record of `extras.bin`, which ends with the page counts of its editions in order, 0 if unknown, unless none has one. No ISBNs mean the first three of its editions, and the identifiers leave out `ol:OL…W` of the work itself (ids below 1,000,000,000 are Open Library works) |
| `people_dictionary`, `details_dictionary` | zstd dictionaries of the two. Each record is a frame of its own; empty if nothing is known |
| `listed_starts`/`listed`, `listed_years` | per language its editions; parallel to it u16 year, top bit set with a cover |
| `tag_starts`/`tags` | per language its tags: texts slug, label, category, varint works, f32 rarity |
| `tagged_starts`/`tagged` | per tag, languages one after the other: places in `listed` of the language |
| `term_starts`/`terms` | every word of titles and names, folded and sorted by bytes, as `tokenize` makes them |
| `posting_starts`/`postings` | per term the editions with it in title, alternate title, series or author |
| `prefixes`, `prefix_matches` | for beginnings of more than 32 terms: u32 first term, end, first item; the 256 most popular editions with any of them. The last row only marks the end |
| `typos` | sorted u32 FNV-1a of a term's first 7 characters without up to two of them, u32 term. Only terms of two or more editions |

Cover sources: 1 DNB (by ISBN), 2 DIGAR (file id), 3 Open Library by ISBN, 4 BookBites (by
ISBN), 5 Open Library cover id.

## JSON export

`books-<language>-<number>.jsonl.gz` hold the same books without the search index, one JSON
object per line. Unknown values are `null` or an empty list. The data keeps the licence of
its [source](pipeline.md#sources), so credit the sources if you pass it on.

| Field | Value |
| --- | --- |
| `id` | number of the book, the same in every language and release |
| `language` | language of the line, a book has one line per language |
| `title`, `subtitle`, `original_title` | text |
| `authors` | `id` and `name` of each |
| `translators` | names |
| `year` | when the book first came out |
| `series` | `name` and `position` |
| `description`, `description_is_machine_translated` | text, true or false |
| `tags` | genres, subjects and themes |
| `isbns` | ISBN-13 of the best known editions |
| `identifiers` | records elsewhere as `source:id`, like `ol:OL893415W` |
| `readers`, `ratings`, `rating` | counts, and the mean up to 5 |
| `editions` | `isbn`, `year`, `publisher`, `pages`, `formats` and `language` of each |

```sh
zcat books-en-*.jsonl.gz | jq --raw-output 'select(.series.name == "Discworld") | .title'
```

## Example

The most popular books with a word in the title or by an author:

```python
import json
import mmap
import struct

parts = json.load(open("books.json"))["parts"]
with open("books.bin", "w+b") as file:
    for part in parts:
        file.write(open(part, "rb").read())
    file.flush()
    data = mmap.mmap(file.fileno(), 0)

sections = {}
for entry in range(struct.unpack_from("<I", data, 8)[0]):
    name, offset, length = struct.unpack_from("<24sQQ", data, 12 + 40 * entry)
    sections[name.rstrip(b"\0").decode()] = offset, length


def numbers(section, start, count):
    return struct.unpack_from(f"<{count}I", data, sections[section][0] + 4 * start)


def varint(at):
    value = shift = 0
    while True:
        byte = data[at]
        value |= (byte & 127) << shift
        at, shift = at + 1, shift + 7
        if byte < 128:
            return value, at


def title(edition):
    at = sections["cards"][0] + numbers("editions", 11 * edition, 3)[2]
    for extra in (1, 1, 0, 0):
        count, at = varint(at)
        for _ in range(count + extra):
            _, at = varint(at)
    tags, at = varint(at)
    length, at = varint(at + tags)
    return data[at : at + length].decode()


def term(number):
    start, end = numbers("term_starts", number, 2)
    terms = sections["terms"][0]
    return data[terms + start : terms + end].decode()


def search(word):
    low, high = 0, sections["term_starts"][1] // 4 - 2
    while low < high:
        middle = (low + high) // 2
        if term(middle).encode() < word.encode():
            low = middle + 1
        else:
            high = middle
    if term(low) != word:
        return []
    start, end = numbers("posting_starts", low, 2)
    return [title(edition) for edition in numbers("postings", start, min(end - start, 5))]


print(search("dune"))
```
