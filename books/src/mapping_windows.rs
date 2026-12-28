// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use std::{fs::File, io, ops::Range, os::windows::io::AsRawHandle, path::PathBuf, ptr};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        Memory::{
            CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
            PAGE_READONLY, PrefetchVirtualMemory, UnmapViewOfFile,
            WIN32_MEMORY_RANGE_ENTRY,
        },
        Threading::GetCurrentProcess,
    },
};

pub struct Mapping {
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    length: usize,
}

unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}

impl Mapping {
    /// Windows cannot map files behind each other as easily, so there must be only one.
    pub fn new(paths: &[PathBuf]) -> io::Result<Mapping> {
        let [path] = paths else {
            return Err(io::Error::other("the parts must be joined to one file"));
        };
        let file = File::open(path)?;
        let length = file.metadata()?.len() as usize;
        let view = unsafe {
            let (file, no_name) = (file.as_raw_handle(), ptr::null());
            let mapping =
                CreateFileMappingW(file, ptr::null(), PAGE_READONLY, 0, 0, no_name);
            if mapping.is_null() {
                return Err(io::Error::last_os_error());
            }
            let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
            let error = io::Error::last_os_error();
            // The view keeps the mapping open.
            CloseHandle(mapping);
            if view.Value.is_null() {
                return Err(error);
            }
            view
        };
        Ok(Mapping { view, length })
    }

    /// Asks for all pages of the ranges at once instead of one read after another.
    pub(crate) fn prefetch(&self, ranges: impl Iterator<Item = Range<usize>>) {
        let ranges = ranges.map(|range| range.start..range.end.min(self.length));
        let ranges = ranges.filter(|range| range.start < range.end);
        let entries: Vec<_> = ranges
            .map(|range| WIN32_MEMORY_RANGE_ENTRY {
                VirtualAddress: self[range.clone()].as_ptr().cast_mut().cast(),
                NumberOfBytes: range.len(),
            })
            .collect();
        if !entries.is_empty() {
            let process = unsafe { GetCurrentProcess() };
            unsafe { PrefetchVirtualMemory(process, entries.len(), entries.as_ptr(), 0) };
        }
    }

    /// Windows takes the memory back by itself.
    pub fn release(&self) {}
}

impl std::ops::Deref for Mapping {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.view.Value.cast(), self.length) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(self.view) };
    }
}
