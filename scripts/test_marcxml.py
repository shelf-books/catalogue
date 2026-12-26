# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

import unittest
import xml.etree.ElementTree as ElementTree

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
