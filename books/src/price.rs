// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use std::fmt;

const CURRENCIES: [(&str, &str); 102] = [
    ("€", "EUR"),
    ("eur", "EUR"),
    ("euro", "EUR"),
    ("euros", "EUR"),
    ("dm", "DEM"),
    ("dem", "DEM"),
    ("F", "FRF"),
    ("f", "FRF"),
    ("ff", "FRF"),
    ("ffr", "FRF"),
    ("frf", "FRF"),
    ("fr", "CHF"),
    ("sfr", "CHF"),
    ("fs", "CHF"),
    ("chf", "CHF"),
    ("fb", "BEF"),
    ("bef", "BEF"),
    ("ats", "ATS"),
    ("ös", "ATS"),
    ("円", "JPY"),
    ("jpy", "JPY"),
    ("yen", "JPY"),
    ("fmk", "FIM"),
    ("fim", "FIM"),
    ("R", "ZAR"),
    ("원", "KRW"),
    ("₩", "KRW"),
    ("krw", "KRW"),
    ("元", "CNY"),
    ("rmb", "CNY"),
    ("rmby", "CNY"),
    ("cny", "CNY"),
    ("nt$", "TWD"),
    ("nt", "TWD"),
    ("twd", "TWD"),
    ("hk$", "HKD"),
    ("hk", "HKD"),
    ("hkd", "HKD"),
    ("s$", "SGD"),
    ("sgd", "SGD"),
    ("$", "USD"),
    ("us$", "USD"),
    ("usd", "USD"),
    ("cad", "CAD"),
    ("aud", "AUD"),
    ("nzd", "NZD"),
    ("£", "GBP"),
    ("gbp", "GBP"),
    ("£e", "EGP"),
    ("£eg", "EGP"),
    ("egp", "EGP"),
    ("nkr", "NOK"),
    ("nok", "NOK"),
    ("skr", "SEK"),
    ("sek", "SEK"),
    ("dkr", "DKK"),
    ("dkk", "DKK"),
    ("zł", "PLN"),
    ("zl", "PLN"),
    ("pln", "PLN"),
    ("kč", "CZK"),
    ("czk", "CZK"),
    ("kčs", "CSK"),
    ("csk", "CSK"),
    ("ft", "HUF"),
    ("huf", "HUF"),
    ("lei", "RON"),
    ("ron", "RON"),
    ("pts", "ESP"),
    ("pta", "ESP"),
    ("ptas", "ESP"),
    ("esp", "ESP"),
    ("lit", "ITL"),
    ("lire", "ITL"),
    ("itl", "ITL"),
    ("hfl", "NLG"),
    ("fl", "NLG"),
    ("nlg", "NLG"),
    ("rub", "RUB"),
    ("руб", "RUB"),
    ("uah", "UAH"),
    ("грн", "UAH"),
    ("lv", "BGN"),
    ("лв", "BGN"),
    ("bgn", "BGN"),
    ("rs", "INR"),
    ("inr", "INR"),
    ("₹", "INR"),
    ("tl", "TRY"),
    ("ytl", "TRY"),
    ("try", "TRY"),
    ("ls", "LVL"),
    ("lvl", "LVL"),
    ("lt", "LTL"),
    ("ltl", "LTL"),
    ("hrk", "HRK"),
    ("kn", "HRK"),
    ("brl", "BRL"),
    ("r$", "BRL"),
    ("xpf", "XPF"),
    ("cfp", "XPF"),
    ("ils", "ILS"),
];

const LOCAL: [(&str, &str, &str); 10] = [
    ("kr", "da", "DKK"),
    ("kr", "no", "NOK"),
    ("kr", "sv", "SEK"),
    ("M", "de", "DDM"),
    ("S", "de", "ATS"),
    ("L", "it", "ITL"),
    ("Y", "ja", "JPY"),
    ("W", "ko", "KRW"),
    ("mk", "fi", "FIM"),
    ("mk", "sv", "FIM"),
];

const REPLACED: [(&str, u32, &str); 5] = [
    ("PLN", 1995, "PLZ"),
    ("RON", 2005, "ROL"),
    ("RUB", 1992, "SUR"),
    ("BGN", 1999, "BGL"),
    ("TRY", 2005, "TRL"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    pub amount: String,
    pub currency: &'static str,
}

impl Price {
    /// Reads the first price of a library record, like `circa EUR 19.-` or `39,50 F`.
    pub fn read(text: &str, language: &str, year: u32) -> Option<Price> {
        let text = text.replace("-.", "0.").replace("-,", "0,");
        let start = text.find(|letter: char| letter.is_ascii_digit())?;
        let (before, rest) = text.split_at(start);
        let (number, after) = rest.split_at(number_length(rest));

        let stated = words(before).rev().take(2);
        let following = words(after).next().filter(|word| !"$£".contains(word));
        let is_following = !after.starts_with(['-', '+', '～']);
        let currency = stated
            .chain(following.filter(|_| is_following))
            .find_map(|word| currency(word, language))
            .or((language == "sv" && number.contains(':')).then_some("SEK"))?;

        let replaced = REPLACED
            .iter()
            .find(|(code, until, _)| *code == currency && (1..*until).contains(&year));
        let currency = replaced.map_or(currency, |(_, _, old)| old);
        Some(Price { amount: amount(number)?, currency })
    }
}

impl fmt::Display for Price {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{} {}", self.currency, self.amount)
    }
}

fn words(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    let is_part = |letter: char| letter.is_alphabetic() || "€$£₩₹".contains(letter);
    text.split(move |letter| !is_part(letter)).filter(|word| !word.is_empty())
}

fn currency(word: &str, language: &str) -> Option<&'static str> {
    let is_letter = word.chars().nth(1).is_none();
    let word = if is_letter { word.to_string() } else { word.to_lowercase() };
    let known = CURRENCIES.iter().find(|(name, _)| *name == word);
    let local =
        LOCAL.iter().find(|(name, spoken, _)| *name == word && *spoken == language);
    known.map(|(_, code)| *code).or(local.map(|(_, _, code)| *code))
}

fn number_length(text: &str) -> usize {
    let digits = |text: &str| {
        text.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(text.len())
    };
    let mut length = digits(text);
    while let Some(separator) = text[length..].chars().next() {
        let following = digits(&text[length + separator.len_utf8()..]);
        let is_joined = match separator {
            ' ' => following == 3,
            '.' | ',' | '\'' => following > 0,
            ':' => following == 2,
            _ => false,
        };
        if !is_joined {
            break;
        }
        length += separator.len_utf8() + following;
    }
    length
}

fn amount(number: &str) -> Option<String> {
    let decimals = number.rsplit(['.', ',', ':']).next().unwrap_or_default().len();
    let has_cents = decimals < number.len() && decimals < 3;
    let cut = if has_cents { number.len() - decimals } else { number.len() };
    let (whole, cents) = number.split_at(cut);
    let whole: String = whole.chars().filter(char::is_ascii_digit).collect();
    let whole: u64 = whole.parse().ok()?;
    let is_free = whole == 0 && cents.chars().all(|digit| digit == '0');
    (!is_free).then(|| format!("{whole}.{cents:0<2}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, language: &str, year: u32) -> String {
        let price = Price::read(text, language, year);
        price.map_or_else(String::new, |price| price.to_string())
    }

    #[test]
    fn reads_prices_as_libraries_write_them() {
        let cases = [
            ("EUR 22.00", "EUR 22.00"),
            (": EUR 24.95", "EUR 24.95"),
            ("20 EUR", "EUR 20.00"),
            ("16,50 EUR", "EUR 16.50"),
            ("circa EUR 19.00", "EUR 19.00"),
            ("EUR ca. 22.00", "EUR 22.00"),
            ("EUR AT 20.50", "EUR 20.50"),
            ("Broschur: EUR 9.99", "EUR 9.99"),
            ("EUR 15.-", "EUR 15.00"),
            ("DM -.80", "DEM 0.80"),
            ("DM 17.90 S 132.00", "DEM 17.90"),
            ("39 F", "FRF 39.00"),
            ("3 050 F", "FRF 3050.00"),
            ("23 F 10", "FRF 23.00"),
            ("Fr.s. 17.10", "CHF 17.10"),
            ("Fr. 1140.- 1", "CHF 1140.00"),
            ("各300円", "JPY 300.00"),
            ("950円+税", "JPY 950.00"),
            ("RMBY3.50", "CNY 3.50"),
            ("NT$200.00", "TWD 200.00"),
            ("$3.50", "USD 3.50"),
            ("£E1.40", "EGP 1.40"),
            ("Lit. 12'000", "ITL 12000.00"),
            ("ITL 34.000", "ITL 34000.00"),
            ("Nkr 1.479.00", "NOK 1479.00"),
            ("104.00Ft", "HUF 104.00"),
            ("100 pts", "ESP 100.00"),
        ];
        for (text, price) in cases {
            assert_eq!(read(text, "en", 2010), price, "{text}");
            assert_eq!(read(price, "en", 2010), price, "{price}");
        }
    }

    #[test]
    fn language_and_year_tell_currencies_apart() {
        assert_eq!(read("kr640.00", "da", 2010), "DKK 640.00");
        assert_eq!(read("kr640.00", "no", 2010), "NOK 640.00");
        assert_eq!(read("kr640.00", "en", 2010), "");
        assert_eq!(read("120:00", "sv", 1990), "SEK 120.00");
        assert_eq!(read("90:50 exkl. moms", "sv", 1990), "SEK 90.50");
        assert_eq!(read("120:00", "en", 1990), "");
        assert_eq!(read("Fmk 65:50", "sv", 1990), "FIM 65.50");
        assert_eq!(read("Mk 158:00", "sv", 1990), "FIM 158.00");
        assert_eq!(read("Y2800", "ja", 1990), "JPY 2800.00");
        assert_eq!(read("Y28.00", "zh", 1990), "");
        assert_eq!(read("W5000", "ko", 1990), "KRW 5000.00");
        assert_eq!(read("M 14.70", "de", 1980), "DDM 14.70");
        assert_eq!(read("L38000", "it", 1980), "ITL 38000.00");
        assert_eq!(read("zł 45", "pl", 1985), "PLZ 45.00");
        assert_eq!(read("zł 45", "pl", 2005), "PLN 45.00");
        assert_eq!(read("zł 45", "pl", 0), "PLN 45.00");
    }

    #[test]
    fn other_numbers_are_no_prices() {
        let others = [
            "",
            "16",
            "22.-",
            "[95-465]",
            "50000 eks",
            "10 cm",
            "75 k",
            "8-25 EUR",
            "978-3-257-26103-5",
            "Nachdruck 2016",
            "450$00",
            "EUR 0.00",
            "13 £ EG",
        ];
        for text in others {
            assert_eq!(read(text, "en", 2010), "", "{text}");
        }
    }
}
