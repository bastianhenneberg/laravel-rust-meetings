//! Sound kept on disk only encrypted: each file with a key of its own, in blocks that can be read from any point.
//!
//! The layout is STREAM (Hoang, Reyhanitabar, Rogaway and Vizár, “Online Authenticated-Encryption and its Nonce-Reuse
//! Misuse-Resistance”, 2015) as `RustCrypto`'s `aead-stream` builds it on AES-256-GCM: a header, then blocks of
//! [`BLOCK`] bytes of sound, each followed by its tag. A block's nonce is the file's random prefix, the block's number
//! and whether it is the last one, so no block can be swapped, dropped or added unnoticed; the header is the associated
//! data of every block. Google's Tink and `age` encrypt files the same way.

use std::fmt;
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;

use aead_stream::{NewStream, StreamBE32, StreamPrimitive};
use aes_gcm::aead::array::Array;
use aes_gcm::aead::array::typenum::U7;
use aes_gcm::aead::{Generate, Key};
use aes_gcm::{Aes256Gcm, KeyInit};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// What a sealed file starts with: the format and its version.
const MAGIC: [u8; 8] = *b"LRMSEAL1";

/// The random part of every block's nonce, a new one for each file.
const PREFIX: usize = 7;

const HEADER: usize = MAGIC.len() + PREFIX;

/// How much sound one block holds.
pub(crate) const BLOCK: usize = 64 * 1024;

const TAG: usize = 16;

const SEALED_BLOCK: usize = BLOCK + TAG;

/// The key of one sealed file. It shows nothing of itself in `Debug`, and only the database keeps it, encrypted with
/// the application's key.
pub(crate) struct FileKey(Key<Aes256Gcm>);

impl FileKey {
    /// A new random key.
    pub(crate) fn generate() -> laravel::Result<Self> {
        Key::<Aes256Gcm>::try_generate()
            .map(Self)
            .map_err(|error| laravel::Error::msg(format!("no randomness for a key: {error}")))
    }

    /// The key written as `text` by [`to_text`](Self::to_text).
    pub(crate) fn from_text(text: &str) -> laravel::Result<Self> {
        let bytes = STANDARD
            .decode(text)
            .map_err(|error| laravel::Error::msg(format!("a file key isn't base64: {error}")))?;
        Key::<Aes256Gcm>::try_from(bytes.as_slice())
            .map(Self)
            .map_err(|error| laravel::Error::msg(format!("a file key has the wrong length: {error}")))
    }

    /// The key as text, for the database.
    pub(crate) fn to_text(&self) -> String {
        STANDARD.encode(self.0.as_slice())
    }

    fn stream(&self, prefix: [u8; PREFIX]) -> StreamBE32<Aes256Gcm> {
        StreamBE32::from_aead(Aes256Gcm::new(&self.0), &Array::<u8, U7>::from(prefix))
    }
}

impl fmt::Debug for FileKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileKey([redacted])")
    }
}

/// Encrypts the file `source` into `target` with `key`. The file appears complete or not at all: it is written beside
/// and renamed when done.
pub(crate) fn seal(source: &Path, target: &Path, key: &FileKey) -> laravel::Result<()> {
    let mut header = [0; HEADER];
    header[..MAGIC.len()].copy_from_slice(&MAGIC);
    let prefix: [u8; PREFIX] = Array::<u8, U7>::try_generate()
        .map_err(|error| laravel::Error::msg(format!("no randomness for a nonce: {error}")))?
        .into();
    header[MAGIC.len()..].copy_from_slice(&prefix);
    let stream = key.stream(prefix);

    let partial = target.with_extension("partial");
    let written = write_sealed(source, &partial, &header, &stream);
    if written.is_err() {
        drop(std::fs::remove_file(&partial));
    }
    written?;
    std::fs::rename(&partial, target)?;
    Ok(())
}

fn write_sealed(
    source: &Path,
    partial: &Path,
    header: &[u8; HEADER],
    stream: &StreamBE32<Aes256Gcm>,
) -> laravel::Result<()> {
    let mut input = File::open(source)?;
    let mut output = File::create(partial)?;
    output.write_all(header)?;
    let mut block = Vec::with_capacity(SEALED_BLOCK);
    let mut next = Vec::with_capacity(BLOCK);
    let mut position: u32 = 0;
    fill(&mut input, &mut block)?;
    loop {
        fill(&mut input, &mut next)?;
        let last = next.is_empty();
        StreamPrimitive::encrypt_in_place(stream, position, last, header, &mut block)
            .map_err(|error| laravel::Error::msg(format!("a block can't be sealed: {error}")))?;
        output.write_all(&block)?;
        if last {
            break;
        }
        std::mem::swap(&mut block, &mut next);
        position = position
            .checked_add(1)
            .ok_or_else(|| laravel::Error::msg("a file is too long to be sealed"))?;
    }
    output.sync_all()?;
    Ok(())
}

/// Reads up to one block from `input` into `buffer`, which is emptied first.
fn fill(input: &mut File, buffer: &mut Vec<u8>) -> std::io::Result<()> {
    buffer.clear();
    Read::take(&mut *input, BLOCK as u64).read_to_end(buffer).map(drop)
}

/// Why a sealed file can't be read, whenever it is read: it was changed, cut short, or never sealed. Unlike a disk that
/// can't be read for a moment, reading it again changes nothing.
#[derive(Debug)]
pub(crate) struct Damaged(&'static str);

impl fmt::Display for Damaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Damaged {}

/// A sealed file, opened with its key.
pub(crate) struct Sealed {
    file: File,
    header: [u8; HEADER],
    stream: StreamBE32<Aes256Gcm>,
    blocks: u64,
    len: u64,
}

impl fmt::Debug for Sealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sealed").field("len", &self.len).finish_non_exhaustive()
    }
}

impl Sealed {
    /// The file at `path`, to be read with `key`.
    ///
    /// Its last block is opened here once: only the real last block passes as the last, so a file cut anywhere is
    /// refused before any sound is read, and so is a wrong key.
    pub(crate) fn open(path: &Path, key: &FileKey) -> laravel::Result<Self> {
        let mut file = File::open(path)?;
        let mut header = [0; HEADER];
        file.read_exact(&mut header).map_err(|error| match error.kind() {
            ErrorKind::UnexpectedEof => laravel::Error::from(Damaged("a sealed file is cut short")),
            _ => error.into(),
        })?;
        if header[..MAGIC.len()] != MAGIC {
            return Err(Damaged("a file isn't sealed").into());
        }
        let mut prefix = [0; PREFIX];
        prefix.copy_from_slice(&header[MAGIC.len()..]);
        let sealed = file.metadata()?.len() - HEADER as u64;
        let blocks = sealed.div_ceil(SEALED_BLOCK as u64).max(1);
        let len = sealed
            .checked_sub(blocks * TAG as u64)
            .ok_or(Damaged("a sealed file is cut short"))?;
        let mut opened = Self {
            file,
            header,
            stream: key.stream(prefix),
            blocks,
            len,
        };
        opened.block(blocks - 1)?;
        Ok(opened)
    }

    /// How many bytes of sound it holds.
    pub(crate) const fn len(&self) -> u64 {
        self.len
    }

    /// The sound from `offset` to the end of its block, at most `max` bytes; nothing at the end.
    ///
    /// # Errors
    ///
    /// When the file can't be read, or a block was changed or doesn't belong where it is.
    pub(crate) fn read_at(&mut self, offset: u64, max: u64) -> laravel::Result<Vec<u8>> {
        if offset >= self.len || max == 0 {
            return Ok(Vec::new());
        }
        let index = offset / BLOCK as u64;
        let mut block = self.block(index)?;
        let from = usize::try_from(offset % BLOCK as u64)?;
        let to = block.len().min(from + usize::try_from(max).unwrap_or(usize::MAX));
        block.truncate(to);
        block.drain(..from);
        Ok(block)
    }

    fn block(&mut self, index: u64) -> laravel::Result<Vec<u8>> {
        let position = u32::try_from(index)?;
        self.file
            .seek(SeekFrom::Start(HEADER as u64 + index * SEALED_BLOCK as u64))?;
        let mut block = Vec::with_capacity(SEALED_BLOCK);
        Read::take(&mut self.file, SEALED_BLOCK as u64).read_to_end(&mut block)?;
        StreamPrimitive::decrypt_in_place(
            &self.stream,
            position,
            index + 1 == self.blocks,
            &self.header,
            &mut block,
        )
        .map_err(|_tag_mismatch| Damaged("a sealed file was changed, or its key is another"))?;
        Ok(block)
    }

    /// All of the sound, read into memory and never written to a disk: for one track, which a transcriber takes whole.
    pub(crate) fn read_all(mut self) -> laravel::Result<Vec<u8>> {
        let mut plain = Vec::with_capacity(usize::try_from(self.len)?);
        for index in 0..self.blocks {
            plain.extend(self.block(index)?);
        }
        Ok(plain)
    }

    /// Writes all of the sound into the file `target`.
    pub(crate) fn unseal_into(mut self, target: &Path) -> laravel::Result<()> {
        let mut output = File::create(target)?;
        for index in 0..self.blocks {
            output.write_all(&self.block(index)?)?;
        }
        output.sync_all().map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("meetings-sealing-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    const CHANGED: &str = "was changed, or its key is another";

    fn sound(len: usize) -> Vec<u8> {
        (0..len).map(|byte| u8::try_from(byte % 251).unwrap()).collect()
    }

    fn sealed(name: &str, plain: &[u8]) -> (std::path::PathBuf, FileKey) {
        let folder = folder(name);
        std::fs::write(folder.join("plain"), plain).unwrap();
        let key = FileKey::generate().unwrap();
        seal(&folder.join("plain"), &folder.join("sealed"), &key).unwrap();
        (folder, key)
    }

    fn read_all(sealed: &mut Sealed) -> Vec<u8> {
        let mut read = Vec::new();
        loop {
            let chunk = sealed.read_at(read.len() as u64, u64::MAX).unwrap();
            if chunk.is_empty() {
                return read;
            }
            read.extend(chunk);
        }
    }

    #[test]
    fn what_is_sealed_reads_back_from_any_point_and_holds_no_plain_sound() {
        for len in [0, 1, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK + 17] {
            let plain = sound(len);
            let (folder, key) = sealed(&format!("len{len}"), &plain);
            let on_disk = std::fs::read(folder.join("sealed")).unwrap();
            assert!(len < 64 || !on_disk.windows(64).any(|window| window == &plain[..64]));

            let mut opened = Sealed::open(&folder.join("sealed"), &key).unwrap();
            assert_eq!(opened.len(), len as u64);
            assert_eq!(read_all(&mut opened), plain);
            for offset in [0, 1, BLOCK as u64 - 1, BLOCK as u64, len.saturating_sub(1) as u64] {
                let chunk = opened.read_at(offset, 5).unwrap();
                let from = usize::try_from(offset).unwrap().min(len);
                let block_end = (from / BLOCK + 1) * BLOCK;
                assert_eq!(chunk, plain[from..(from + 5).min(len).min(block_end)]);
            }
            assert_eq!(opened.read_at(len as u64, 5).unwrap(), Vec::<u8>::new());
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    fn refused(path: &Path, key: &FileKey) -> String {
        let error = Sealed::open(path, key).unwrap_err();
        assert!(error.is::<Damaged>(), "{error}");
        error.to_string()
    }

    #[test]
    fn a_file_that_isnt_there_is_not_damaged() {
        let folder = folder("not-there");
        let error = Sealed::open(&folder.join("sealed"), &FileKey::generate().unwrap()).unwrap_err();
        assert!(!error.is::<Damaged>(), "{error}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn another_key_reads_nothing() {
        let (folder, _) = sealed("other-key", &sound(100));
        assert!(refused(&folder.join("sealed"), &FileKey::generate().unwrap()).contains(CHANGED));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_changed_swapped_or_dropped_block_is_refused() {
        let plain = sound(3 * BLOCK);
        let (folder, key) = sealed("tampered", &plain);
        let path = folder.join("sealed");
        let original = std::fs::read(&path).unwrap();
        let block = |index: usize| HEADER + index * SEALED_BLOCK..HEADER + (index + 1) * SEALED_BLOCK;

        let mut changed = original.clone();
        changed[HEADER + 3] ^= 1;
        std::fs::write(&path, &changed).unwrap();
        assert!(
            Sealed::open(&path, &key)
                .unwrap()
                .read_at(0, 1)
                .unwrap_err()
                .to_string()
                .contains(CHANGED)
        );

        let mut swapped = original.clone();
        let first = original[block(0)].to_vec();
        swapped[block(0)].copy_from_slice(&original[block(1)]);
        swapped[block(1)].copy_from_slice(&first);
        std::fs::write(&path, &swapped).unwrap();
        assert!(
            Sealed::open(&path, &key)
                .unwrap()
                .read_at(0, 1)
                .unwrap_err()
                .to_string()
                .contains(CHANGED)
        );

        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_key_survives_the_database_and_shows_nothing() {
        let key = FileKey::generate().unwrap();
        assert_eq!(FileKey::from_text(&key.to_text()).unwrap().0, key.0);
        assert_eq!(format!("{key:?}"), "FileKey([redacted])");
        assert!(
            FileKey::from_text("c2hvcnQ=")
                .unwrap_err()
                .to_string()
                .contains("wrong length")
        );
    }

    #[test]
    fn unsealing_writes_the_sound_back() {
        let plain = sound(2 * BLOCK + 5);
        let (folder, key) = sealed("unseal", &plain);
        Sealed::open(&folder.join("sealed"), &key)
            .unwrap()
            .unseal_into(&folder.join("back"))
            .unwrap();
        assert_eq!(std::fs::read(folder.join("back")).unwrap(), plain);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_cut_anywhere_is_refused_when_opened() {
        let plain = sound(3 * BLOCK + 500);
        let (folder, key) = sealed("cut", &plain);
        let path = folder.join("sealed");
        let original = std::fs::read(&path).unwrap();
        for full in 1..=3 {
            for rest in [0, 1, TAG - 1, TAG, TAG + 1, SEALED_BLOCK - 1] {
                let Some(cut) = original.get(..HEADER + full * SEALED_BLOCK + rest) else {
                    continue;
                };
                if cut.len() == original.len() {
                    continue;
                }
                std::fs::write(&path, cut).unwrap();
                assert!(
                    refused(&path, &key).contains(CHANGED),
                    "{full} full blocks and {rest} bytes of the next"
                );
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
