// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

#![no_main]

use catalogue::libraries::Source;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(end) = data.iter().position(|&byte| byte == b'\n') else {
        return;
    };
    let name = std::str::from_utf8(&data[..end]).unwrap_or_default();
    let Some(source) = Source::named(name) else {
        return;
    };
    let _ = source.parse(&data[end + 1..]);
});
