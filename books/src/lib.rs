// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

mod books;
pub mod isbn;
pub mod price;
pub mod search;
pub mod words;

pub use books::*;

use bytemuck::Pod;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 4] = b"SHWB";
pub const FORMAT: u32 = 3;
pub const NAME_BYTES: usize = 24;
pub const ENTRY_BYTES: usize = NAME_BYTES + 16;
pub const INDEX: &str = "books.json";

#[derive(Serialize, Deserialize)]
pub struct Index {
    pub format: u32,
    pub release: String,
    pub size: usize,
    pub sha256: String,
    pub parts: Vec<String>,
    #[serde(default)]
    pub part_sha256: Vec<String>,
}

impl Index {
    pub fn read(directory: &Path) -> io::Result<Index> {
        Ok(serde_json::from_slice(&fs::read(directory.join(INDEX))?)?)
    }
}

pub struct Mapping {
    start: *mut u8,
    length: usize,
}

unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}

impl Mapping {
    pub fn new(paths: &[PathBuf]) -> io::Result<Mapping> {
        let files = paths.iter().map(File::open).collect::<io::Result<Vec<_>>>()?;
        let sizes = files
            .iter()
            .map(|file| Ok(file.metadata()?.len() as usize))
            .collect::<io::Result<Vec<_>>>()?;
        let length = sizes.iter().sum::<usize>();
        let reserved = unsafe {
            let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE;
            let null = std::ptr::null_mut();
            libc::mmap(null, length.max(1), libc::PROT_NONE, flags, -1, 0)
        };
        if reserved == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let mapping = Mapping { start: reserved.cast(), length };
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let mut offset: usize = 0;
        for (file, size) in files.iter().zip(sizes) {
            if !offset.is_multiple_of(page) {
                return Err(io::Error::other("a part is not a whole number of pages"));
            }
            mapping.place(file, offset, size)?;
            offset += size;
        }
        Ok(mapping)
    }

    fn place(&self, file: &File, offset: usize, size: usize) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        if size == 0 {
            return Ok(());
        }
        let placed = unsafe {
            let at = self.start.add(offset).cast();
            let flags = libc::MAP_SHARED | libc::MAP_FIXED;
            libc::mmap(at, size, libc::PROT_READ, flags, file.as_raw_fd(), 0)
        };
        match placed == libc::MAP_FAILED {
            true => Err(io::Error::last_os_error()),
            false => Ok(()),
        }
    }

    /// Asks for all pages of the ranges at once instead of one read after another.
    fn prefetch(&self, ranges: impl Iterator<Item = Range<usize>>) {
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let mut pages: Vec<usize> = ranges
            .flat_map(|range| range.start / page..range.end.div_ceil(page))
            .filter(|number| number * page < self.length)
            .collect();
        pages.sort_unstable();
        pages.dedup();
        for run in pages.chunk_by(|one, next| one + 1 == *next) {
            let start = unsafe { self.start.add(run[0] * page) };
            unsafe { libc::madvise(start.cast(), run.len() * page, libc::MADV_WILLNEED) };
        }
    }

    pub fn release(&self) {
        unsafe { libc::madvise(self.start.cast(), self.length, libc::MADV_DONTNEED) };
    }
}

impl std::ops::Deref for Mapping {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.start, self.length) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.start.cast(), self.length.max(1)) };
    }
}

pub struct Database {
    bytes: Mapping,
    sections: HashMap<String, Range<usize>>,
}

impl Database {
    pub fn map(path: &Path) -> io::Result<Database> {
        Database::map_parts(&[path.to_path_buf()])
    }

    pub fn map_release(directory: &Path) -> io::Result<(Index, Database)> {
        let index = Index::read(directory)?;
        let paths: Vec<PathBuf> =
            index.parts.iter().map(|part| directory.join(part)).collect();
        let database = Database::map_parts(&paths)?;
        if database.bytes.len() != index.size {
            return Err(io::Error::other("the parts do not have the listed size"));
        }
        Ok((index, database))
    }

    pub fn map_parts(paths: &[PathBuf]) -> io::Result<Database> {
        let bytes = Mapping::new(paths)?;
        let path = paths.first().cloned().unwrap_or_default();
        let broken = || io::Error::other(format!("{}: not a books.bin", path.display()));
        let sections = read_sections(&bytes).ok_or_else(broken)?;
        Ok(Database { bytes, sections })
    }

    fn prefetch(&self, ranges: impl Iterator<Item = Range<usize>>) {
        self.bytes.prefetch(ranges);
    }

    pub fn release_memory(&self) {
        self.bytes.release();
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn has(&self, name: &str) -> bool {
        self.sections.contains_key(name)
    }

    pub fn range(&self, name: &str) -> Range<usize> {
        self.sections.get(name).cloned().unwrap_or_default()
    }

    pub fn bytes(&self, name: &str) -> &[u8] {
        &self.bytes[self.range(name)]
    }

    pub fn column<T: Pod>(&self, name: &str) -> &[T] {
        bytemuck::cast_slice(self.bytes(name))
    }

    pub fn lists<T: Pod>(&self, starts: &str, items: &str) -> Lists<'_, T> {
        Lists { starts: self.column(starts), items: self.column(items) }
    }

    fn at<T: Pod>(&self, range: &Range<usize>) -> &[T] {
        bytemuck::cast_slice(&self.bytes[range.clone()])
    }
}

fn read_sections(bytes: &[u8]) -> Option<HashMap<String, Range<usize>>> {
    let word =
        |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let long =
        |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    if bytes.get(..4)? != MAGIC || word(4)? != FORMAT {
        return None;
    }
    let entries = (0..word(8)? as usize).map(|index| {
        let entry = 12 + index * ENTRY_BYTES;
        let name = std::str::from_utf8(bytes.get(entry..entry + NAME_BYTES)?).ok()?;
        let start = long(entry + NAME_BYTES)? as usize;
        let end = start.checked_add(long(entry + NAME_BYTES + 8)? as usize)?;
        bytes.get(start..end)?;
        Some((name.trim_end_matches('\0').to_string(), start..end))
    });
    entries.collect()
}

pub struct Lists<'a, T> {
    starts: &'a [u32],
    items: &'a [T],
}

impl<'a, T> Lists<'a, T> {
    pub fn len(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> &'a [T] {
        &self.items[self.starts[index] as usize..self.starts[index + 1] as usize]
    }
}
