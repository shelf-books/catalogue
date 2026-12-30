# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

import json
import tempfile
import unittest
from pathlib import Path

import translate

STORY = "A long story about a quiet town where nobody has ever seen the sea or a ship."


class ReversingEngine:
    def __init__(self):
        self.prompts = []

    def translate(self, prompts, temperature):
        self.prompts += prompts
        texts = [prompt.rsplit("\n\n", 1)[1] for prompt in prompts]
        return [" ".join(word[::-1] for word in text.split()) for text in texts]


def request(work, text=STORY, title="", source_title="", language="en"):
    return {
        "work": work,
        "title": title,
        "source_title": source_title,
        "source_language": language,
        "text": text,
    }


class RunTest(unittest.TestCase):
    def setUp(self):
        self.directory = Path(tempfile.mkdtemp())
        self.inbox, self.output = self.directory / "inbox", self.directory / "output"
        self.inbox.mkdir()

    def ask(self, name, *requests):
        lines = "".join(json.dumps(row) + "\n" for row in requests)
        (self.inbox / f"{name}.jsonl").write_text(lines, encoding="utf-8")

    def run_with(self, engine):
        translate.run(engine, self.inbox, self.output)

    def test_most_read_books_of_all_languages_come_first(self):
        self.ask("requests-de", request(5), request(2))
        self.ask("titles-fr", request(9, "The Silent Town"))
        works = [work for _, work, _ in translate.requests(self.inbox)]
        self.assertEqual(works, [9, 5, 2])

    def test_a_stopped_run_goes_on(self):
        self.ask("requests-de", request(1))
        self.run_with(ReversingEngine())
        with (self.output / "texts.jsonl").open("a") as file:
            file.write('["translations-de", 2, "cut o')
        self.ask("requests-de", request(1), request(2))
        engine = ReversingEngine()
        self.run_with(engine)
        self.assertEqual(len(engine.prompts), 1)
        self.run_with(engine)
        self.assertEqual(len(engine.prompts), 1)
        texts = translate.read_segment(self.output / "translations-de.bin")
        self.assertEqual(texts.keys(), {1, 2})

    def test_rejected_texts_are_tried_twice_and_left_out(self):
        self.ask("requests-ru", request(1))
        engine = ReversingEngine()
        self.run_with(engine)
        self.run_with(engine)
        self.assertEqual(len(engine.prompts), 2)
        self.assertFalse((self.output / "translations-ru.bin").exists())


class TextTest(unittest.TestCase):
    def test_the_title_of_the_book_is_given(self):
        known = request(1, "Poppy is a mouse.", "Im Düsterwald.", "Poppy")
        term = "Poppy translates to Im Düsterwald\n"
        self.assertIn(term, translate.prompt(known, "de"))
        unnamed = request(1, STORY, "Im Düsterwald", "Poppy")
        self.assertNotIn("translates to", translate.prompt(unnamed, "de"))

    def test_faulty_translations_are_rejected(self):
        chinese = "從前有一座安靜的小鎮，那裡從來沒有人見過大海，也沒有見過船。"
        for text, language, reason in [
            ("", "de", "empty"),
            ("Kurz.", "de", "length"),
            ("und so weiter " * 6, "de", "repetition"),
            ("船在海上。" * 6, "zh", "repetition"),
            (STORY, "de", "untranslated"),
            (STORY[::-1], "ru", "script"),
            (STORY[::-1], "de", None),
            (chinese, "zh", None),
        ]:
            self.assertEqual(translate.rejection(request(1), text, language), reason)

    def test_segments_are_read_back(self):
        path = Path(tempfile.mkdtemp(), "titles-de.bin")
        texts = {7: "Die Stadt", 300: "", 70000: "Straße"}
        translate.write_segment(path, texts)
        self.assertEqual(translate.read_segment(path), texts)


if __name__ == "__main__":
    unittest.main()
