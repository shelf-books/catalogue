# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

import csv
import io
import json
import tempfile
import unittest
import xml.etree.ElementTree as ElementTree
import zipfile

import marcxml


def subfields(text, tag):
    fields = ElementTree.fromstring(text).findall(f"datafield[@tag='{tag}']")
    return [{part.get("code"): part.text for part in found} for found in fields]


class MarcxmlTest(unittest.TestCase):
    def test_record_escapes_text_and_places_year_and_language(self):
        fields = [marcxml.title_field("Salt & Stone : a tale / Mara Vell.")]
        found = marcxml.record("7", "eng", "1999", fields)
        fixed = ElementTree.fromstring(found).find("controlfield[@tag='008']").text
        self.assertEqual((fixed[7:11], fixed[35:38]), ("1999", "eng"))
        expected = {"a": "Salt & Stone", "b": "a tale", "c": "Mara Vell."}
        self.assertEqual(subfields(found, "245"), [expected])

    def test_original_script_is_preferred_to_the_romanised_text(self):
        self.assertEqual(marcxml.original_script("Kalyāṇa.,कल्याण."), "कल्याण.")
        latin = "Vell, Mara, 1950-"
        self.assertEqual(marcxml.original_script(latin), latin)

    def test_chinese_names_lose_years_and_roles(self):
        self.assertEqual(marcxml.chinese_name("今村翔吾, 1984- 文字作者"), "今村翔吾")
        self.assertEqual(marcxml.chinese_name("楊濟鴻 1959- 著"), "楊濟鴻")
        self.assertEqual(marcxml.chinese_name("羅秉祥"), "羅秉祥")
        self.assertEqual(marcxml.chinese_name("林小瑜 譯者"), "")

    def test_seattle_languages_come_from_the_subjects_or_the_isbn(self):
        spanish = "Spanish language materials, Cats Fiction"
        self.assertEqual(marcxml.seattle_language(["9780000000002"], spanish), "spa")
        self.assertIsNone(
            marcxml.seattle_language(["9780000000002"], "Somali language materials")
        )
        self.assertEqual(marcxml.seattle_language(["9785000000007"], ""), "rus")

    def test_greek_authors_lose_roles_and_coauthors(self):
        self.assertEqual(marcxml.greek_author("Βελής Μ.-Πορτ Ν."), "Βελής, Μ.")
        self.assertEqual(marcxml.greek_author("Μάρα Βελή | Νίνα Πορτ"), "Μάρα Βελή")
        self.assertEqual(marcxml.greek_author("Κείμενο: Μάρα Βελή"), "Μάρα Βελή")
        self.assertEqual(marcxml.greek_author("Συλλογικό έργο"), "")

    def test_piedmont_titles_lose_marks_parts_and_notes(self):
        rows = [
            ("8804420014", '"[2]: Il *figlio di Nettuno : fiaba; scritto da M."',
             "De_Carlo, Mara <1952>"),
            ("9788834600573", "*CittÃ\xa0. - Asti, 1992. ((Catalogo.", "*ARPA <Asti>"),
            ("9788864202822", "Vol. 1", "Vell, Mara"),
        ]
        with tempfile.NamedTemporaryFile("w", suffix=".csv") as file:
            file.write("isbn;titolo;autore;editore;aaediz\n")
            file.writelines(f"{';'.join(row)};Einaudi;1999\n" for row in rows)
            file.flush()
            novel, show = marcxml.piedmont(file.name)
        expected = {"a": "Il figlio di Nettuno", "b": "fiaba"}
        self.assertEqual(subfields(novel, "245"), [expected])
        self.assertEqual(subfields(novel, "100"), [{"a": "De Carlo, Mara"}])
        self.assertEqual(subfields(show, "245"), [{"a": "Città"}])
        self.assertEqual(subfields(show, "100"), [])

    def test_hongkong_rows_become_volumes_without_companies_sets_and_textbooks(self):
        def row(author, title, subject, number):
            cells = ["1", author, *[""] * 9, title, "", "", "香港", "明窗", "2021", "", ""]
            return [*cells, subject, "", number, "", "", "", ""]

        rows = [
            ["順序編號", "著者1"],
            row("朱斌", "爆笑校園. 37 / 朱斌著.", "漫畫", "978-988-88304-0-0 (平裝)"),
            row("Stone Limited", "HONG<P> Kong ferns /by Ada Vell. = 蕨", "Science",
                "978-988-8638-64-2 (pbk.), 978-988-8638-72-7 (set)"),
            row("Vell, Ada", "Maths today", "Textbooks", "978-988-8641-56-7"),
        ]
        with tempfile.NamedTemporaryFile("w", suffix=".csv") as file:
            csv.writer(file).writerows(rows)
            file.flush()
            comic, ferns = marcxml.hongkong(file.name)
        expected = {"a": "爆笑校園", "n": "37", "c": "朱斌著."}
        self.assertEqual(subfields(comic, "245"), [expected])
        self.assertEqual(subfields(comic, "100"), [{"a": "朱斌"}])
        expected = {"a": "Hong Kong ferns", "c": "by Ada Vell."}
        self.assertEqual(subfields(ferns, "245"), [expected])
        self.assertEqual(subfields(ferns, "020"), [{"a": "9789888638642"}])
        self.assertEqual(subfields(ferns, "100"), [])

    def test_montreal_copies_are_one_book_and_films_none(self):
        columns = ["Type-document", "Titre", "Variante-titre", "Auteur", "Editeur",
                   "Annee", "Nombre-pages", "Langue", "Collection", "ISN"]
        novel = ["LV_Fiction J", "Les passagers.", "Vent du nord", "Vell, Ada,", "Boréal",
                 "c1999.", "48 p. :", "fre", "", "2890372588 (br.)"]
        film = ["DVD J", "Le vent", "", "", "", "", "1 DVD", "fre", "", "9782234011957"]
        lines = io.StringIO()
        csv.writer(lines).writerows([columns, novel, novel, film])
        with tempfile.NamedTemporaryFile(suffix=".zip") as file:
            with zipfile.ZipFile(file, "w") as archive:
                archive.writestr("livres.csv", lines.getvalue())
            file.flush()
            [found] = marcxml.montreal(file.name)
        expected = {"a": "Les passagers. Vent du nord"}
        self.assertEqual(subfields(found, "245"), [expected])
        self.assertEqual(subfields(found, "655"), [{"a": "Fiction jeunesse"}])

    def test_rome_properties_are_followed_from_node_to_node(self):
        title = marcxml.BIBFRAME + "instanceTitle"
        value = marcxml.BIBFRAME + "titleValue"
        nodes = {
            "book": {title: [{"value": "title"}]},
            "title": {value: [{"value": "La marea"}]},
        }
        found = marcxml.bibframe(nodes, "book", "instanceTitle", "titleValue")
        self.assertEqual(found, "La marea")
        self.assertEqual(marcxml.bibframe(nodes, "book", "creator", "label"), "")

    def test_catalan_titles_get_their_article_back(self):
        titles = {
            "Mar en calma/La": "La Mar en calma",
            "Art de navegar/L' [ePub]": "L'Art de navegar",
            "Fars i ports/III": "Fars i ports/III",
        }
        for stated, title in titles.items():
            self.assertEqual(marcxml.catalan_title(stated), title)

    def test_catalan_books_need_an_isbn_and_are_no_maps_or_reports(self):
        book = {
            "t_tol": "Fars i ports", "autors_es": "Vell (dir.), Mara/Port, Nina",
            "idioma": "Català/Castellà", "isbn_issn": "84-000-0000-1", "pvp": "10",
            "sinopsi_en_catal": "Una costa.", "sinopsi_en_castell": "Una costa, dos.",
        }
        others = [
            book | {"isbn_issn": "0212-307X", "ean": "9770214667009"},
            book | {"col_lecci": "1:50 000"},
            book | {"t_tol": "Memòria 1998"},
        ]
        with tempfile.NamedTemporaryFile("w", suffix=".json") as file:
            json.dump([book, *others], file)
            file.flush()
            [found] = marcxml.gencat(file.name)
        self.assertEqual(subfields(found, "020"), [{"a": "8400000001", "c": "EUR 10"}])
        self.assertEqual(subfields(found, "520"), [{"a": "Una costa."}])
        self.assertEqual(subfields(found, "100"), [])
        editor, author = subfields(found, "700")
        self.assertEqual(editor, {"a": "Vell, Mara", "4": "edt"})
        self.assertEqual(author, {"a": "Port, Nina", "4": "aut"})

    def test_ufg_rows_become_repeated_fields(self):
        rows = [
            ("1", "650", "", "4", "a", "Mar"),
            ("1", "650", "", "4", "x", "Brasil"),
            ("1", "650", "", "4", "a", "Sal"),
        ]
        found = marcxml.record("1", "por", "1978", marcxml.ufg_fields(rows))
        expected = [{"a": "Mar", "x": "Brasil"}, {"a": "Sal"}]
        self.assertEqual(subfields(found, "650"), expected)


if __name__ == "__main__":
    unittest.main()
