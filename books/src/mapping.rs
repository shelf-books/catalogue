// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use std::{fs::File, io, ops::Range, path::PathBuf};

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
    pub(crate) fn prefetch(&self, ranges: impl Iterator<Item = Range<usize>>) {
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
