#!/usr/bin/env python3
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

"""Convert the files of a source that has no MARC records to MARCXML, on stdout."""

import argparse
import csv
import gzip
import io
import itertools
import json
import re
import sys
import xml.etree.ElementTree as ElementTree
import zipfile
from xml.sax.saxutils import escape, unescape

ISBN = re.compile(r"97[89]\d{10}|\d{9}[\dX]")
CONTROL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f]")
NATIVE = re.compile(
    r"[\u0400-\u04ff\u0590-\u06ff\u0900-\u097f\u3040-\u9fff\uac00-\ud7af]"
)
CHINESE_ROLE = re.compile(r"\s+\S*(?:作者|著|編|繪|作|撰)$")
ONIX = "{http://ns.editeur.org/onix/3.0/reference}"
ONIX_ROLES = {"A01": "aut", "A12": "ill", "B01": "edt", "B06": "trl", "E07": "nrt"}
ONIX_BINDINGS = {"BB": "twarda", "BC": "brosz", "E": "e-book"}
SHEET = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
BIBFRAME = "http://bibframe.org/vocab/"
GREEK = re.compile(r"[\u0370-\u03ff\u1f00-\u1fff]")
GREEK_ROLE = re.compile(
    r"^(?:κείμεν[οα]\b\W*|συλλογικ[όο]\b.*|(?:του|της)\s+)", re.IGNORECASE)
GREEK_COLUMNS = {
    "Κωδικός Βιβλίου": "code", "Κωδικός βιβλιογραφικής εγγραφής": "code",
    "record_id": "code", "Τίτλος": "title", "Υπότιτλος": "subtitle",
    "Συγγραφείς": "author", "Συγγραφέας ή δημιουργός": "author",
    "contributors": "author", "isbn": "isbn", "Έτος Έκδοσης": "year",
    "Έτος έκδοσης": "year", "publication_year": "year",
    "Εκδοτικός Οίκος": "publisher", "Εκδότης": "publisher",
}
CATALAN_LANGUAGES = {
    "Català": "cat", "Castellà": "spa", "Anglès": "eng", "Francès": "fre",
    "Alemany": "ger", "Italià": "ita", "Rus": "rus", "Àrab": "ara", "Xinès": "chi",
    "Hebreu": "heb", "Neerlandès": "dut", "Portuguès": "por", "Japonès": "jpn",
}
CATALAN_ARTICLE = re.compile(
    r"^(.+)/(L'|El|La|Els|Les|En|Una?|Los?|Las|Il|Le|The|An?|D(?:er|ie|as))$")
CATALAN_FORMAT = re.compile(r"\s*[\[(](?:digital|seebook|pdf|epub|e-?book)[\])]", re.I)
CATALAN_ROLE = re.compile(r"\s*\([^)]*\)")
# Maps, discs, statistics and reports of the administration.
CATALAN_NO_BOOK = re.compile(
    r"1:\d+[ .]000|\b(?:cd|dvd|vhs|mapa)\b|\bpal\)|vídeo|\bestad[ií]sti"
    r"|^(?:memòria|anuari|informe|pressupost|enquesta|cens|comptes|pla d|balanç)", re.I)
ISBN_LANGUAGES = {
    "9780": "eng", "9781": "eng", "9798": "eng", "9782": "fre", "97910": "fre",
    "9783": "ger", "9784": "jpn", "9785": "rus", "9787": "chi", "97880": "cze",
    "97882": "nor", "97883": "pol", "97884": "spa", "97885": "por", "97887": "dan",
    "97888": "ita", "97889": "kor", "97890": "dut", "97891": "swe", "97912": "ita",
    "978607": "spa", "978950": "spa", "978956": "spa", "978957": "chi", "978958": "spa",
    "978960": "gre", "978618": "gre", "978968": "spa", "978970": "spa", "978986": "chi",
    "978987": "spa",
}
# `2: Il *figlio di Nettuno`, `[2]: Un *cuore`, `Volume 2: *E noi balliamo`
PIEDMONT_PART = re.compile(r"^(?:[^\W\d]+\.? )?\[?(?:\d+|[IVX]+)\]?\.?: ?(?=.{4})")
PIEDMONT_NOTES = re.compile(r"\. - .*|\(\(.*| ?; ?(?:scritto|traduzione|illustra).*")
PIEDMONT_NUMBER = re.compile(r"(?:vol(?:ume)?)?(?!\d{4})[\W\d]*", re.I)
HONGKONG_NO_BOOK = re.compile(
    r"教科書|練習|教材|教師用書|作業|考試|試卷|文憑|年鑒|政府|textbook|workbook|exercise"
    r"|exam|government|teacher's|listed companies|hkdse|legal publications|law books"
    r"|ordinances|law reports|\bissue \d", re.I)
HONGKONG_VOLUME = re.compile(
    r"(.+?)\. ?(?:book |vol(?:ume|\.)? )?[第卷]?(\d{1,3})[冊集卷期部輯]?(?:, (.+))?", re.I)
HONGKONG_BODY = re.compile(
    r"編輯|編委|委員會|公司|出版社|協會|學會|中心|團隊|小組|組$|研究|工作室|書局|學校|大學"
    r"|\b(?:limited|ltd|company|cent(?:re|er)|society|authority|association|museum|school"
    r"|department|institute|council|team|university|group|studio|services?)\b", re.I)
HONGKONG_CAPITALS = re.compile(r"^(?:[A-Z']{4,}|NEW|KEY)(?= [ -~]*[a-z])")
HONGKONG_SET = re.compile(r"[\d-]{10,}X? *\((?:set|套裝?|全)[^)]*\)", re.I)
LANGUAGE_NAMES = {
    "Arabic": "ara", "Chinese": "chi", "French": "fre", "German": "ger",
    "Hebrew": "heb", "Hindi": "hin", "Italian": "ita", "Japanese": "jpn",
    "Korean": "kor", "Polish": "pol", "Portuguese": "por", "Russian": "rus",
    "Spanish": "spa", "Swedish": "swe", "Telugu": "tel", "Turkish": "tur",
    "Ukrainian": "ukr",
}


def isbns(text):
    return ISBN.findall(text.replace("-", "").upper())


def year_of(text):
    found = re.search(r"(?:1[5-9]|20)\d\d", text)
    return found.group() if found else "    "


def field(tag, *subfields):
    texts = ((code, CONTROL.sub("", text or "").strip()) for code, text in subfields)
    inner = "".join(
        f'<subfield code="{code}">{escape(text)}</subfield>'
        for code, text in texts
        if text
    )
    opening = f'<datafield tag="{tag}" ind1=" " ind2=" ">'
    return f"{opening}{inner}</datafield>" if inner else ""


def title_field(statement):
    statement = statement.replace(" ／ ", " / ").replace(" ： ", " : ")
    title, _, credit = statement.partition(" / ")
    main, _, rest = title.rstrip(" /").partition(" : ")
    return field("245", ("a", main), ("b", rest), ("c", credit))


def number_fields(text, price=""):
    return [field("020", ("a", isbn), ("c", price)) for isbn in isbns(text)]


def record(control, language, year, fields):
    leader = "<leader>00000nam a2200000   4500</leader>"
    fixed = f"000000s{year}    xx            000 | {language}  "
    controls = [("001", control), ("008", fixed)]
    tags = "".join(
        f'<controlfield tag="{tag}">{escape(text)}</controlfield>'
        for tag, text in controls
    )
    return f"<record>{leader}{tags}{''.join(fields)}</record>"


def table(path, delimiter=","):
    csv.field_size_limit(1 << 30)
    with open(path, encoding="utf-8-sig", errors="replace", newline="") as file:
        yield from csv.DictReader(file, delimiter=delimiter)


def doab(path):
    for row in table(path):
        values = {key: (value or "").split("||") for key, value in row.items() if key}
        language = re.search(r"\[(\w{3})\]", values["dc.language"][0])
        if values["dc.type"][0] != "book" or not language:
            continue
        numbers = " ".join(values["oapen.relation.isbn"] + values["dc.identifier.isbn"])
        publisher = values["oapen.relation.isPublishedBy_publisher.name"][0]
        yield record(row["id"], language[1], year_of(values["dc.date.issued"][0]), [
            *number_fields(numbers),
            field("100", ("a", values["dc.contributor.author"][0])),
            field("245", ("a", values["dc.title"][0]),
                  ("b", values["dc.title.alternative"][0])),
            field("264", ("b", publisher)),
            field("520", ("a", values["dc.description.abstract"][0])),
            *(field("700", ("a", name), ("4", "edt"))
              for name in values["dc.contributor.editor"] if name),
        ])


def isbn_language(number):
    number = number if len(number) == 13 else f"978{number}"
    known = (ISBN_LANGUAGES.get(number[:length]) for length in (6, 5, 4))
    return next(filter(None, known), None)


def seattle_language(numbers, subjects):
    materials = re.search(r"(\w+) language materials", subjects)
    if materials:
        return LANGUAGE_NAMES.get(materials[1])
    return isbn_language(numbers[0])


def seattle(path):
    with open(path, encoding="utf-8") as file:
        for book in json.load(file):
            numbers = [isbn for isbn in isbns(book.get("isbn", "")) if len(isbn) == 13]
            subjects = book.get("subjects", "")
            language = seattle_language(numbers, subjects) if numbers else None
            if not language or "title" not in book:
                continue
            year = year_of(book.get("publicationyear", ""))
            yield record(book["bibnum"], language, year, [
                *number_fields(" ".join(numbers)),
                field("100", ("a", book.get("author", ""))),
                title_field(book["title"]),
                field("264", ("b", book.get("publisher", ""))),
                *(field("655", ("a", subject)) for subject in subjects.split(", ")),
            ])


def ufg_fields(rows):
    """One row is one subfield, and an `a` starts the next field of the same tag."""
    fields = []
    previous = None
    for _, tag, _, _, code, text in rows:
        if tag != previous or code == "a":
            fields.append((tag, []))
        fields[-1][1].append((code, text))
        previous = tag
    return [field(tag.zfill(3), *subfields) for tag, subfields in fields]


def ufg(path):
    with open(path, encoding="utf-8", errors="replace", newline="") as file:
        rows = (row for row in csv.reader(file) if len(row) == 6)
        for control, lines in itertools.groupby(rows, key=lambda row: row[0]):
            lines = list(lines)
            fixed = next((text for _, tag, *_, text in lines if tag == "8"), "")
            fields = ufg_fields(line for line in lines if line[4])
            yield record(control, fixed[35:38].lower(), year_of(fixed[7:11]), fields)


def chinese_name(text):
    credits = [credit.strip(" ,") for credit in re.split(r"[;；]", text)]
    author = next((credit for credit in credits if "譯" not in credit), "")
    name = re.sub(r"[,\s]*\d{4}\s*-\s*(?:\d{4})?[,.]?", " ", author)
    return CHINESE_ROLE.sub("", name).strip(" ,")


def taiwan(path):
    for row in table(path):
        title = re.split(r"\s=|\. ", row["題名"] or "")[0]
        author = row.get("編著者") or row.get("作者") or ""
        if not NATIVE.search(title) or "學位論文" in author:
            continue
        number = row["ISBN"] or ""
        price = re.search(r"NT\$\s*[\d,]+", number)
        place, _, imprint = (row.get("出版項") or "").partition(" : ")
        publisher = row.get("出版者") or re.sub(r",[^,]*$", "", imprint) or place
        control = row.get("系統號") or "".join(isbns(number)[:1])
        yield record(control, "chi", year_of(row["出版年"] or ""), [
            *number_fields(number, price.group() if price else ""),
            field("100", ("a", chinese_name(author))),
            title_field(title),
            field("264", ("b", publisher)),
        ])


def original_script(text):
    """`Kalyāṇa.,कल्याण.` is a romanised text and the original."""
    parts = re.split(r"(?<=[.\])?!]),\s?(?=\S)", text)
    return next((part for part in parts if NATIVE.search(part)), parts[0])


def hathi(path):
    previous = None
    with gzip.open(path, "rt", encoding="utf-8", errors="replace") as file:
        for line in file:
            columns = line.rstrip("\n").split("\t")
            control, numbers, language = columns[3], columns[8], columns[18]
            if control == previous or not numbers or columns[19] != "BK":
                continue
            previous = control
            imprint = original_script(columns[12]).rpartition(",")[0]
            yield record(control, language, year_of(columns[16]), [
                *number_fields(numbers),
                field("100", ("a", original_script(columns[25]))),
                title_field(original_script(columns[11])),
                field("264", ("b", imprint)),
            ])


def onix_text(element, path):
    found = element.find("/".join(ONIX + name for name in path.split("/")))
    return (found.text or "").strip() if found is not None else ""


def eisbn_record(product):
    details = product.find(f"{ONIX}DescriptiveDetail")
    form = onix_text(details, "ProductForm")
    is_single = onix_text(details, "ProductComposition") == "00"
    if not is_single or form[:1] not in ("B", "E", "0"):
        return None
    titles = {
        onix_text(title, "TitleType"): title.find(f"{ONIX}TitleElement")
        for title in details.iter(f"{ONIX}TitleDetail")
    }
    languages = {
        onix_text(language, "LanguageRole"): onix_text(language, "LanguageCode")
        for language in details.iter(f"{ONIX}Language")
    }
    main = titles.get("01")
    if main is None:
        return None
    credits = [
        (onix_text(credit, "PersonNameInverted"),
         ONIX_ROLES.get(onix_text(credit, "ContributorRole")))
        for credit in details.iter(f"{ONIX}Contributor")
    ]
    author = next((name for name, role in credits if role == "aut"), "")
    prices = product.iter(f"{ONIX}Price")
    price = next((onix_text(price, "PriceAmount") for price in prices), "")
    subjects = [
        (onix_text(subject, "SubjectSchemeIdentifier"),
         onix_text(subject, "SubjectHeadingText") or onix_text(subject, "SubjectCode"))
        for subject in details.iter(f"{ONIX}Subject")
    ]
    series = [
        collection.find(f".//{ONIX}TitleElement")
        for collection in details.findall(f"{ONIX}Collection")
        if onix_text(collection, "CollectionType") == "10"
    ]
    series = [element for element in series if element is not None]
    year = onix_text(product, "PublishingDetail/PublishingDate/Date")
    imprint = onix_text(product, "PublishingDetail/Imprint/ImprintName")
    binding = ONIX_BINDINGS.get(form, ONIX_BINDINGS.get(form[:1], ""))
    original = titles.get("03")
    return record(
        onix_text(product, "RecordReference").removeprefix("pl-eisbn-"),
        languages.get("01", "pol"),
        year_of(year),
        [
            field("020", ("a", onix_text(product, "ProductIdentifier/IDValue")),
                  ("q", binding), ("c", price and f"PLN {price}")),
            field("041", ("h", languages.get("02", ""))),
            *(field("080", ("a", text)) for scheme, text in subjects if scheme == "09"),
            field("100", ("a", author)),
            field("240", ("a", onix_text(original, "TitleText")))
            if original is not None and "02" in languages else "",
            field("245", ("a", onix_text(main, "TitleText")),
                  ("n", onix_text(main, "PartNumber")),
                  ("b", onix_text(main, "Subtitle"))),
            field("264", ("b", imprint)),
            *(field("490", ("a", onix_text(element, "TitleText")),
                    ("v", onix_text(element, "PartNumber"))) for element in series),
            *(field("655", ("a", text)) for scheme, text in subjects if scheme == "20"),
            *(field("700", ("a", name), ("4", role)) for name, role in credits
              if role and name != author),
        ],
    )


def bibframe(nodes, name, *path):
    """The first text or address behind a path of properties."""
    for step in path:
        values = nodes.get(name, {}).get(BIBFRAME + step)
        if not values:
            return ""
        name = values[0]["value"]
    return name


def rome(path):
    with open(path, encoding="utf-8") as file:
        nodes = json.load(file)
    for name, node in nodes.items():
        numbers = isbns(" ".join(
            isbn["value"] for isbn in node.get(f"{BIBFRAME}isbn", [])))
        if not numbers:
            continue
        stated = bibframe(nodes, name, "instanceOf", "language").rpartition("/")[2]
        language = stated.lower() or isbn_language(numbers[0])
        if not language:
            continue
        author = (bibframe(nodes, name, "creator", "label")
                  or bibframe(nodes, name, "instanceOf", "creator", "label"))
        author = re.sub(r"\s*<.*|\*| :(?= )", "", author)
        year = year_of(bibframe(nodes, name, "publication", "providerDate"))
        title = bibframe(nodes, name, "instanceTitle", "titleValue")
        subtitle = bibframe(nodes, name, "instanceTitle", "subtitle")
        if not re.search(r"[^\W\d_]", title):
            title, subtitle = subtitle, ""
        original = bibframe(nodes, name, "instanceOf", "workTitle", "titleValue")
        yield record(name.rpartition("/")[2], language, year, [
            *number_fields(" ".join(numbers)),
            field("082", ("a", bibframe(nodes, name, "classification",
                                        "classificationNumber"))),
            field("100", ("a", author.replace("_", " "))),
            field("240", ("a", original)) if original != title else "",
            field("245", ("a", title.replace("*", "")), ("b", subtitle)),
            field("264", ("b", bibframe(nodes, name, "publication", "providerName",
                                        "label"))),
            field("490", ("a", bibframe(nodes, name, "series", "authorizedAccessPoint")),
                  ("v", bibframe(nodes, name, "resourcePart"))),
        ])


def sheet_cells(row, texts):
    cells = {}
    for cell in row:
        text = cell.findtext(f"{SHEET}v", "")
        is_shared = text and cell.get("t") == "s"
        column = cell.get("r").rstrip("0123456789")
        cells[column] = texts[int(text)] if is_shared else text
    return cells


def spreadsheet(path):
    with zipfile.ZipFile(path) as archive:
        strings = ElementTree.parse(archive.open("xl/sharedStrings.xml")).getroot()
        texts = ["".join(part.text or "" for part in item.iter(f"{SHEET}t"))
                 for item in strings]
        header = None
        for _, row in ElementTree.iterparse(archive.open("xl/worksheets/sheet1.xml")):
            if row.tag != f"{SHEET}row":
                continue
            cells = sheet_cells(row, texts)
            row.clear()
            if header is None:
                header = cells
                continue
            yield {title: cells.get(column, "") for column, title in header.items()}


def greek_rows(path):
    if path.endswith(".xlsx"):
        return spreadsheet(path)
    with open(path, encoding="utf-8-sig") as file:
        delimiter = ";" if ";" in file.readline() else ","
    return table(path, delimiter)


def greek_author(text):
    """`Θωίδης Ι.-Χανιωτάκης Ν.` names two authors, the surnames first."""
    named = GREEK_ROLE.sub("", text.strip())
    first = re.split(r"\s*[|,;&]\s*|\.\s*-\s*", named)[0]
    return re.sub(r"^(\S{3,}) (\w)\.?$", r"\1, \2.", first)


def greek(path):
    library = path.rpartition("/")[2].partition(".")[0]
    for row in greek_rows(path):
        values = {
            GREEK_COLUMNS.get(name, name.lower()): unescape(text or "").strip()
            for name, text in row.items() if name
        }
        numbers = isbns(values["isbn"])
        is_greek = GREEK.search(values["title"])
        language = "gre" if is_greek else numbers and isbn_language(numbers[0])
        if not numbers or not language or language == "gre" and not is_greek:
            continue
        subtitle = values.get("subtitle", "").split(" | ")[0]
        yield record(f"{library}{values['code']}", language, year_of(values["year"]), [
            *number_fields(" ".join(numbers)),
            field("100", ("a", greek_author(values["author"]))),
            field("245", ("a", values["title"]), ("b", subtitle)),
            field("264", ("b", values["publisher"])),
        ])


def catalan_title(text):
    """`Presons de Franco/Les (seebook)` is `Les Presons de Franco`."""
    title = CATALAN_FORMAT.sub("", text).strip()
    moved = CATALAN_ARTICLE.match(title)
    if not moved:
        return title
    gap = "" if moved[2].endswith("'") else " "
    return f"{moved[2]}{gap}{moved[1]}"


def catalan_values(row):
    """The catalogues of sold and free publications name their columns differently."""
    names = {
        "title": ("t_tol", "titol"), "subtitle": ("subt_tol",),
        "authors": ("autors_es",), "publisher": ("editorial", "organisme_editor"),
        "year": ("any_edici", "any_edicio"), "series": ("col_lecci", "colleccio"),
        "volume": ("n_m_col_lecci", "num_colleccio"), "language": ("idioma",),
        "isbn": ("isbn_issn",), "ean": ("ean",), "price": ("pvp",),
        "cat": ("sinopsi_en_catal", "sinopsi_en_catala"),
        "spa": ("sinopsi_en_castell", "sinopsi_en_castella"),
    }
    texts = {
        name: next((row[column] for column in columns if column in row), "").strip()
        for name, columns in names.items()
    }
    return {name: "" if text == "N/A" else text for name, text in texts.items()}


def gencat(path):
    with open(path, encoding="utf-8") as file:
        rows = json.load(file)
    for values in map(catalan_values, rows):
        codes = (values["isbn"].replace("-", ""), values["ean"])
        number = next((code for code in codes if ISBN.fullmatch(code)), None)
        language = CATALAN_LANGUAGES.get(re.split(r"[/|]", values["language"])[0])
        is_book = not CATALAN_NO_BOOK.search(f"{values['title']}\n{values['series']}")
        if not number or not language or not is_book:
            continue
        credits = [name for name in re.split(r"[/|]", values["authors"]) if name]
        people = [(CATALAN_ROLE.sub("", name), "edt" if "(" in name else "aut")
                  for name in credits]
        author = people[0][0] if people and people[0][1] == "aut" else ""
        price = values["price"]
        is_card = "seebook" in values["title"].lower()
        yield record(f"gencat{number}", language, year_of(values["year"]), [
            *number_fields(number, f"EUR {price}" if price.strip("0.") else ""),
            field("100", ("a", author)),
            field("245", ("a", catalan_title(values["title"])),
                  ("b", values["subtitle"])),
            field("264", ("b", values["publisher"])),
            field("490", ("a", values["series"]), ("v", values["volume"])),
            field("520", ("a", "" if is_card else values.get(language, ""))),
            *(field("700", ("a", name), ("4", role)) for name, role in people
              if name != author),
        ])


def encoded_once(text):
    try:
        return text.encode("latin-1").decode("utf-8")
    except UnicodeError:
        return text


def piedmont(path):
    """`*` marks the word a title is filed under, `De_Carlo` a name of two words."""
    for row in table(path, ";"):
        row = {name: encoded_once(text or "") for name, text in row.items()}
        numbers = isbns(row["isbn"])
        language = numbers and isbn_language(numbers[0])
        title = re.sub(r'^"(.*)"$', r"\1", row["titolo"]).replace('""', '"')
        title = PIEDMONT_PART.sub("", PIEDMONT_NOTES.sub("", title))
        if not language or PIEDMONT_NUMBER.fullmatch(title.split(" : ")[0]):
            continue
        author = re.split(r" <| : ", row["autore"].replace("_", " "))[0]
        yield record(f"piedmont{numbers[0]}", language, year_of(row["aaediz"]), [
            *number_fields(numbers[0]),
            field("100", ("a", "" if author[:1] == "*" else author.replace("*", ""))),
            title_field(title.replace("*", "")),
            field("264", ("b", row["editore"])),
        ])


def hongkong_title(text):
    """`HONG<P> Kong banking law /by Mara Vell. = 香港` starts in capitals for the index."""
    title = re.split(r"\s*=\s", text.replace("<P>", ""))[0]
    title, *credit = re.split(r"\s/\s*", title, maxsplit=1)
    title = re.sub(r"\s+:\s*", " : ", re.sub(r"\.(?=[A-Z][a-z])", ". ", title))
    title = HONGKONG_CAPITALS.sub(lambda word: word[0].capitalize(), title)
    return title.strip(" ."), *credit


def hongkong_field(title, credit=""):
    volume = HONGKONG_VOLUME.fullmatch(title)
    if not volume:
        return title_field(f"{title} / {credit}")
    main, number, part = volume.groups()
    return field("245", ("a", main), ("n", number), ("p", part), ("c", credit))


def hongkong(path):
    with open(path, encoding="utf-8-sig", newline="") as file:
        rows = [[" ".join(cell.split()) for cell in row] for row in csv.reader(file)]
    for row in rows:
        if not row[0].isdigit():
            continue
        # The lists have no column of subjects before the third quarter of 2018.
        subject, number = (row[19], row[21]) if len(row) > 24 else ("", row[20])
        numbers = HONGKONG_SET.sub("", number)
        title, *credit = hongkong_title(row[11])
        if not isbns(numbers) or HONGKONG_NO_BOOK.search(f"{subject}\n{title}"):
            continue
        names = [re.sub(r"\s*\(.*", "", name).strip() for name in row[1:11]]
        people = [name for name in names if name and not HONGKONG_BODY.search(name)]
        is_edited = re.match("(?:chief )?edited ", "".join(credit))
        language = "chi" if NATIVE.search(title) else "eng"
        series, _, volume = row[17].partition(" ; ")
        yield record(f"hongkong{isbns(numbers)[0]}", language, year_of(row[16]), [
            *number_fields(numbers),
            field("100", ("a", people[0] if people and not is_edited else "")),
            hongkong_field(title, *credit),
            field("264", ("b", row[15])),
            field("490", ("a", series), ("v", volume)),
            field("655", ("a", subject)),
        ])


def montreal(path):
    """Every copy has a row of its own."""
    seen = set()
    with zipfile.ZipFile(path) as archive, archive.open(archive.namelist()[0]) as file:
        lines = io.TextIOWrapper(file, "utf-8", errors="replace", newline="")
        for row in csv.DictReader(lines):
            numbers = isbns(row["ISN"] or "")
            is_book = row["Type-document"].startswith(("LV_", "Nouveauté"))
            is_printed = re.search(r"\d\D* p(?:\.|ages)", row["Nombre-pages"] or "")
            if not numbers or numbers[0] in seen or not is_book or not is_printed:
                continue
            seen.add(numbers[0])
            title = row["Titre"].rstrip(' :/=;"-')
            part = row["Variante-titre"].rstrip(" .")
            is_part = title.endswith(".") and part.lower() not in title.lower()
            audience = " jeunesse" if row["Type-document"].endswith(" J") else ""
            kind = "Fiction" if "Fiction" in row["Type-document"] else "Livre"
            yield record(f"montreal{numbers[0]}", row["Langue"], year_of(row["Annee"]), [
                *number_fields(row["ISN"]),
                field("100", ("a", row["Auteur"])),
                field("245", ("a", f"{title} {part}" if is_part else title)),
                field("264", ("b", row["Editeur"])),
                field("490", ("a", row["Collection"])),
                field("655", ("a", kind + audience)),
            ])


def eisbn(path):
    with gzip.open(path, "rb") as file:
        for _, element in ElementTree.iterparse(file):
            if element.tag != f"{ONIX}Product":
                continue
            found = eisbn_record(element)
            element.clear()
            if found:
                yield found


def main():
    sources = [doab, seattle, ufg, taiwan, hathi, eisbn, rome, greek, gencat, piedmont,
               hongkong, montreal]
    converters = {source.__name__: source for source in sources}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", choices=converters)
    parser.add_argument("files", nargs="+")
    arguments = parser.parse_args()

    for path in arguments.files:
        for found in converters[arguments.source](path):
            sys.stdout.write(found + "\n")


if __name__ == "__main__":
    main()
