use bytemuck::Pod;
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 4] = b"SHWB";
pub const FORMAT: u32 = 3;
pub const PART_BYTES: usize = 256 << 20;
const ALIGNMENT: usize = 8;
const NAME_BYTES: usize = 24;
const ENTRY_BYTES: usize = NAME_BYTES + 16;
const INDEX: &str = "books.json";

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

struct Mapping {
    start: *mut u8,
    length: usize,
}

unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}

impl Mapping {
    fn new(paths: &[PathBuf]) -> io::Result<Mapping> {
        let files = paths.iter().map(File::open).collect::<io::Result<Vec<_>>>()?;
        let sizes = files
            .iter()
            .map(|file| Ok(file.metadata()?.len() as usize))
            .collect::<io::Result<Vec<_>>>()?;
        let length = sizes.iter().sum::<usize>();
        let reserved = unsafe {
            let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS;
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
            let flags = libc::MAP_PRIVATE | libc::MAP_FIXED;
            libc::mmap(at, size, libc::PROT_READ, flags, file.as_raw_fd(), 0)
        };
        match placed == libc::MAP_FAILED {
            true => Err(io::Error::last_os_error()),
            false => Ok(()),
        }
    }
}

impl Mapping {
    fn release(&self) {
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
    sections: FxHashMap<String, Range<usize>>,
}

impl Database {
    pub fn open(directory: &Path, work: &Path) -> io::Result<Database> {
        let index: Index = serde_json::from_slice(&fs::read(directory.join(INDEX))?)?;
        let whole = work.join("previous.bin");
        let mut output = BufWriter::new(File::create(&whole)?);
        for part in &index.parts {
            io::copy(&mut File::open(directory.join(part))?, &mut output)?;
        }
        output.into_inner()?.sync_all()?;
        let database = Database::map(&whole)?;
        if database.bytes.len() != index.size {
            return Err(io::Error::other("the parts do not have the listed size"));
        }
        Ok(database)
    }

    pub fn map(path: &Path) -> io::Result<Database> {
        Database::map_parts(&[path.to_path_buf()])
    }

    /// Maps the parts of a published release in `directory`, as listed in `books.json`,
    /// one behind the other without joining them on disk.
    pub fn map_release(directory: &Path) -> io::Result<(Index, Database)> {
        let index: Index = serde_json::from_slice(&fs::read(directory.join(INDEX))?)?;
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

    /// Drops the pages read so far from the resident memory of this process; they are
    /// read again from the page cache or the disk when needed.
    pub fn release_memory(&self) {
        self.bytes.release();
    }

    pub fn has(&self, name: &str) -> bool {
        self.sections.contains_key(name)
    }

    pub fn bytes(&self, name: &str) -> &[u8] {
        let range = self.sections.get(name).cloned().unwrap_or_default();
        &self.bytes[range]
    }

    pub fn column<T: Pod>(&self, name: &str) -> &[T] {
        bytemuck::cast_slice(self.bytes(name))
    }

    pub fn lists<T: Pod>(&self, starts: &str, items: &str) -> Lists<'_, T> {
        Lists { starts: self.column(starts), items: self.column(items) }
    }
}

fn read_sections(bytes: &[u8]) -> Option<FxHashMap<String, Range<usize>>> {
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

pub type Sections = Vec<(String, Vec<u8>)>;

pub fn section<T: Pod>(name: &str, items: &[T]) -> (String, Vec<u8>) {
    (name.to_string(), bytemuck::cast_slice(items).to_vec())
}

fn padding(length: usize) -> usize {
    length.next_multiple_of(ALIGNMENT) - length
}

fn header(sections: &[(String, usize)]) -> Vec<u8> {
    let mut header = Vec::new();
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&FORMAT.to_le_bytes());
    header.extend_from_slice(&(sections.len() as u32).to_le_bytes());
    let mut offset = header.len() + sections.len() * ENTRY_BYTES;
    offset += padding(offset);
    for (name, length) in sections {
        assert!(name.len() <= NAME_BYTES, "section name {name} is too long");
        let mut padded = name.as_bytes().to_vec();
        padded.resize(NAME_BYTES, 0);
        header.extend_from_slice(&padded);
        header.extend_from_slice(&(offset as u64).to_le_bytes());
        header.extend_from_slice(&(*length as u64).to_le_bytes());
        offset += length + padding(*length);
    }
    header.resize(header.len() + padding(header.len()), 0);
    header
}

struct Parts {
    directory: PathBuf,
    part_bytes: usize,
    names: Vec<String>,
    digests: Vec<String>,
    whole: Sha256,
    part: Option<(BufWriter<File>, Sha256, usize)>,
    size: usize,
}

impl Parts {
    fn write(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            if self.part.is_none() {
                let name = format!("books.bin.{:03}", self.names.len());
                let file = BufWriter::new(File::create(self.directory.join(&name))?);
                self.names.push(name);
                self.part = Some((file, Sha256::new(), 0));
            }
            let (file, digest, written) = self.part.as_mut().expect("open part");
            let taken = bytes.len().min(self.part_bytes - *written);
            file.write_all(&bytes[..taken])?;
            digest.update(&bytes[..taken]);
            self.whole.update(&bytes[..taken]);
            *written += taken;
            self.size += taken;
            bytes = &bytes[taken..];
            if *written == self.part_bytes {
                self.close()?;
            }
        }
        Ok(())
    }

    fn close(&mut self) -> io::Result<()> {
        if let Some((file, digest, _)) = self.part.take() {
            file.into_inner()?.sync_all()?;
            self.digests.push(hex(&digest.finalize()));
        }
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub struct Writer {
    spill: PathBuf,
    sections: Vec<(String, usize)>,
}

impl Writer {
    pub fn new(spill: &Path) -> io::Result<Writer> {
        fs::create_dir_all(spill)?;
        Ok(Writer { spill: spill.to_path_buf(), sections: Vec::new() })
    }

    fn spilled(&self, index: usize) -> PathBuf {
        self.spill.join(format!("section-{index:03}"))
    }

    pub fn add(&mut self, (name, bytes): (String, Vec<u8>)) {
        let path = self.spilled(self.sections.len());
        fs::write(&path, &bytes)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        self.sections.push((name, bytes.len()));
    }

    pub fn extend(&mut self, sections: Sections) {
        sections.into_iter().for_each(|section| self.add(section));
    }

    pub fn finish(
        self,
        directory: &Path,
        release: &str,
        part_bytes: usize,
    ) -> io::Result<Index> {
        assert!(part_bytes.is_multiple_of(4096), "parts are whole memory pages");
        fs::create_dir_all(directory)?;
        let mut parts = Parts {
            directory: directory.to_path_buf(),
            part_bytes,
            names: Vec::new(),
            digests: Vec::new(),
            whole: Sha256::new(),
            part: None,
            size: 0,
        };
        parts.write(&header(&self.sections))?;
        for (index, (_, length)) in self.sections.iter().enumerate() {
            let path = self.spilled(index);
            parts.write(&fs::read(&path)?)?;
            parts.write(&[0; ALIGNMENT][..padding(*length)])?;
            fs::remove_file(path)?;
        }
        parts.close()?;
        let index = Index {
            format: FORMAT,
            release: release.to_string(),
            size: parts.size,
            sha256: hex(&parts.whole.finalize()),
            parts: parts.names,
            part_sha256: parts.digests,
        };
        let path = directory.join(INDEX);
        let partial = path.with_extension("json.partial");
        fs::write(&partial, serde_json::to_vec_pretty(&index)?)?;
        fs::rename(partial, path)?;
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_join_to_the_whole_database() {
        let directory =
            std::env::temp_dir().join(format!("parts-{}", std::process::id()));
        let numbers: Vec<u32> = (0..5000).collect();
        let mut writer = Writer::new(&directory.join("spill")).expect("writer");
        writer.add(section("numbers", &numbers));
        writer.add(("text".into(), b"abc".to_vec()));
        let index = writer.finish(&directory, "test", 4096).expect("write");
        assert_eq!(index.parts.len(), index.size.div_ceil(4096));
        assert_eq!(index.part_sha256.len(), index.parts.len());

        let work = directory.join("work");
        fs::create_dir_all(&work).expect("work directory");
        let database = Database::open(&directory, &work).expect("open");
        assert_eq!(database.column::<u32>("numbers"), numbers.as_slice());
        assert_eq!(database.bytes("text"), b"abc");
        assert!(!database.has("missing"));
        let (_, mapped) = Database::map_release(&directory).expect("map parts");
        assert_eq!(mapped.column::<u32>("numbers"), numbers.as_slice());
        assert_eq!(mapped.bytes("text"), b"abc");
        fs::remove_dir_all(directory).expect("clean up");
    }
}
