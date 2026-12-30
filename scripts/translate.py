#!/usr/bin/env python3
# Copyright the Shelf contributors
# SPDX-License-Identifier: MIT

"""Translates texts that books and authors lack in a language, on a graphics card.

    translate.py <model directory> <inbox> <output>

The inbox holds `<kind>-<language>.jsonl` files, most read first, one request per line.
The kinds `requests` (descriptions), `bios` and `titles` become `translations-`, `bios-`
and `titles-<language>.bin` in the output. `texts.jsonl` there keeps every finished batch,
so a run that was stopped goes on where it was.
"""

import json
import sys
import unicodedata
import zlib
from collections import defaultdict
from pathlib import Path

MAGIC = b"SHLT"
VERSION = 1
KINDS = {"requests": "translations", "bios": "bios", "titles": "titles"}
LANGUAGES = {
    "ar": "Arabic", "bg": "Bulgarian", "ca": "Catalan", "cs": "Czech", "da": "Danish",
    "de": "German", "el": "Greek", "en": "English", "es": "Spanish", "et": "Estonian",
    "fi": "Finnish", "fr": "French", "he": "Hebrew", "hi": "Hindi", "hr": "Croatian",
    "hu": "Hungarian", "it": "Italian", "ja": "Japanese", "ko": "Korean",
    "lt": "Lithuanian", "lv": "Latvian", "nl": "Dutch", "no": "Norwegian",
    "pl": "Polish", "pt": "Portuguese", "ro": "Romanian", "ru": "Russian",
    "sr": "Serbian", "sv": "Swedish", "te": "Telugu", "tr": "Turkish",
    "uk": "Ukrainian", "zh": "Traditional Chinese",
}
SCRIPTS = {
    "ar": ("ARABIC",), "bg": ("CYRILLIC",), "el": ("GREEK",), "he": ("HEBREW",),
    "hi": ("DEVANAGARI",), "ja": ("CJK", "HIRAGANA", "KATAKANA"), "ko": ("HANGUL",),
    "ru": ("CYRILLIC",), "sr": ("CYRILLIC",), "te": ("TELUGU",), "uk": ("CYRILLIC",),
    "zh": ("CJK",),
}
MIN_SCRIPT_SHARE = 0.5
# Letters of these languages say as much as several of an alphabet.
LETTER_WEIGHTS = {"zh": 3.5, "ja": 2.2, "ko": 2}
LENGTH_RATIOS = (0.5, 2)
SHORT_TEXT = 60
COPIED_SHARE = 0.3
BATCH = 2000

TERM = "Reference the following translations:\n{} translates to {}\n\n"
PROMPT = (
    "Translate the following text into {}. Note that you should **only output the "
    "translated result without any additional explanation**:\n\n{}"
)


def prompt(request, language):
    source, title = request["source_title"], request["title"].rstrip(" .")
    is_named = title and source != title and source in request["text"]
    term = TERM.format(source, title) if source and is_named else ""
    return term + PROMPT.format(LANGUAGES[language], request["text"])


def grams(parts, size):
    count = len(parts) - size + 1
    return [tuple(parts[start : start + size]) for start in range(count)]


def is_repeating(text):
    words = text.split()
    # Chinese and Japanese have no spaces.
    is_spaced = len(text) < 15 * len(words)
    found = grams(words, 3) if is_spaced else grams(text, 6)
    return len(found) > 9 and len(set(found)) < len(found) / 2


def is_copied(source, target):
    known, found = (set(grams(text.lower().split(), 4)) for text in (source, target))
    return target == source or len(known & found) > COPIED_SHARE * len(known)


def script_share(text, scripts):
    letters = [unicodedata.name(letter, "") for letter in text if letter.isalpha()]
    return sum(name.startswith(scripts) for name in letters) / max(len(letters), 1)


def rejection(request, target, language):
    source, origin = request["text"], request["source_language"]
    if not target:
        return "empty"
    weights = LETTER_WEIGHTS.get(language, 1) / LETTER_WEIGHTS.get(origin, 1)
    ratio = len(target) / len(source) * weights
    if len(source) > SHORT_TEXT and not LENGTH_RATIOS[0] <= ratio <= LENGTH_RATIOS[1]:
        return "length"
    if len(source) <= SHORT_TEXT and len(target) > 3 * SHORT_TEXT:
        return "length"
    if is_repeating(target) and not is_repeating(source):
        return "repetition"
    if is_copied(source, target):
        return "untranslated"
    scripts = SCRIPTS.get(language)
    if scripts and script_share(target, scripts) < MIN_SCRIPT_SHARE:
        return "script"
    return None


class Engine:
    def __init__(self, model):
        from vllm import LLM

        self.model = LLM(
            model, max_model_len=4096, max_num_seqs=256, gpu_memory_utilization=0.78
        )

    def translate(self, prompts, temperature):
        from vllm import SamplingParams

        sampling = SamplingParams(
            temperature=temperature,
            top_p=0.6,
            top_k=20,
            repetition_penalty=1.05,
            max_tokens=1500,
        )
        chats = [[{"role": "user", "content": text}] for text in prompts]
        results = self.model.chat(chats, sampling, use_tqdm=False)
        return [result.outputs[0].text.strip() for result in results]


def translated(engine, batch):
    """The accepted texts of a batch. What is rejected gets a second, freer try."""
    texts, reasons = {}, defaultdict(int)
    for temperature in (0, 0.7):
        left = [job for job in batch if job[:2] not in texts]
        prompts = [prompt(request, name.split("-")[1]) for name, _, request in left]
        found = engine.translate(prompts, temperature) if left else []
        reasons.clear()
        for (name, work, request), text in zip(left, found):
            reason = rejection(request, text, name.split("-")[1])
            if reason:
                reasons[reason] += 1
            else:
                texts[name, work] = text
    return texts, dict(reasons)


def requests(inbox):
    """Every request, the most read of all files first."""
    ranked = []
    for path in sorted(Path(inbox).glob("*.jsonl")):
        kind, language = path.stem.split("-")
        with path.open(encoding="utf-8") as lines:
            found = [json.loads(line) for line in lines]
        name = f"{KINDS[kind]}-{language}"
        ranked.extend((rank, name, row["work"], row) for rank, row in enumerate(found))
    ranked.sort(key=lambda job: job[:3])
    return [job[1:] for job in ranked]


def load(path):
    if not path.exists():
        return {}
    texts = {}
    for line in path.read_text(encoding="utf-8").split("\n"):
        try:
            name, work, text = json.loads(line)
        except ValueError:  # The computer went off while this line was written.
            continue
        texts[name, work] = text
    return texts


def save(path, texts):
    with path.open("a", encoding="utf-8") as file:
        file.write("\n")
        for key, text in texts.items():
            file.write(json.dumps([*key, text], ensure_ascii=False) + "\n")


def varint(buffer, value):
    while value >= 0x80:
        buffer.append(value & 0x7F | 0x80)
        value >>= 7
    buffer.append(value)


def read_varint(body, cursor):
    value, shift = 0, 0
    while True:
        byte = body[cursor]
        cursor += 1
        value |= (byte & 0x7F) << shift
        if byte < 0x80:
            return value, cursor
        shift += 7


def read_segment(path):
    body = zlib.decompress(Path(path).read_bytes()[8:], -zlib.MAX_WBITS)
    texts, cursor, work = {}, 0, 0
    while cursor < len(body):
        delta, cursor = read_varint(body, cursor)
        length, cursor = read_varint(body, cursor)
        work += delta
        texts[work] = body[cursor : cursor + length].decode()
        cursor += length
    return texts


def write_segment(path, texts):
    body, previous = bytearray(), 0
    for work in sorted(texts):
        text = texts[work].encode()
        varint(body, work - previous)
        varint(body, len(text))
        body += text
        previous = work
    compressor = zlib.compressobj(9, zlib.DEFLATED, -zlib.MAX_WBITS)
    packed = compressor.compress(bytes(body)) + compressor.flush()
    Path(path).write_bytes(MAGIC + VERSION.to_bytes(4, "little") + packed)


def run(engine, inbox, output):
    output = Path(output)
    output.mkdir(parents=True, exist_ok=True)
    done = load(output / "texts.jsonl")
    left = [job for job in requests(inbox) if job[:2] not in done]
    for start in range(0, len(left), BATCH):
        batch = left[start : start + BATCH]
        texts, reasons = translated(engine, batch)
        # An empty text says that this request was tried.
        fresh = {job[:2]: texts.get(job[:2], "") for job in batch}
        save(output / "texts.jsonl", fresh)
        done |= fresh
        print(f"{start + len(batch)} of {len(left)}, rejected {reasons}", flush=True)
    segments = defaultdict(dict)
    for (name, work), text in done.items():
        if text:
            segments[name][work] = text
    for name, texts in segments.items():
        write_segment(output / f"{name}.bin", texts)


if __name__ == "__main__":
    model, inbox, output = sys.argv[1:]
    run(Engine(model), inbox, output)
