// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Parser for the uncompressed Glide64 texture cache stream.

use crate::error::{Context, Error, Result};
use crate::texture::Texture;
use std::io::{ErrorKind, Read};

/// Little endian reader which tracks the current stream offset.
pub struct CacheReader<R> {
    inner: R,
    pos: u64,
}

fn truncated() -> Error {
    Error::new("File stream ended too early")
}

impl<R: Read> CacheReader<R> {
    pub fn new(inner: R) -> Self {
        CacheReader { inner, pos: 0 }
    }

    /// Offset of the next byte to be read.
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// Fills `buf` as far as possible and returns the number of bytes read.
    /// Only a short count signals the end of the stream.
    fn fill(&mut self, buf: &mut [u8]) -> Result<usize> {
        let mut done = 0;
        while done < buf.len() {
            match self.inner.read(&mut buf[done..]) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::from(e).context("Error while reading input")),
            }
        }
        self.pos += done as u64;
        Ok(done)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut buf = [0u8; N];
        if self.fill(&mut buf)? != N {
            return Err(truncated());
        }
        Ok(buf)
    }

    pub fn read_u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    pub fn read_u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn read_u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    /// Reads `len` bytes. The buffer grows with the data actually read, so a
    /// bogus length in a damaged file cannot trigger a huge allocation.
    pub fn read_bytes(&mut self, len: u32) -> Result<Vec<u8>> {
        const CHUNK: usize = 64 * 1024;
        let mut data = Vec::new();
        let mut remaining = len as usize;

        while remaining > 0 {
            let start = data.len();
            let chunk = remaining.min(CHUNK);
            data.try_reserve(chunk)
                .map_err(|_| Error::new("Could not allocate memory"))?;
            data.resize(start + chunk, 0);
            if self.fill(&mut data[start..])? != chunk {
                return Err(truncated());
            }
            remaining -= chunk;
        }
        Ok(data)
    }

    /// Reads the header of the next texture entry, without its content.
    /// Returns `None` at the clean end of the stream, i.e. when no byte of a
    /// new entry is left.
    pub fn read_header(&mut self) -> Result<Option<Texture>> {
        let mut checksum = [0u8; 8];
        match self
            .fill(&mut checksum)
            .context("Failed to read file checksum")?
        {
            0 => return Ok(None),
            8 => {}
            _ => return Err(truncated().context("Failed to read file checksum")),
        }

        Ok(Some(Texture {
            checksum: u64::from_le_bytes(checksum),
            width: self.read_u32().context("Failed to read file width")?,
            height: self.read_u32().context("Failed to read file height")?,
            format: self.read_u16().context("Failed to read file format")?,
            small_lod_log2: self
                .read_u32()
                .context("Failed to read file smallLodLog2")?,
            large_lod_log2: self
                .read_u32()
                .context("Failed to read file largeLodLog2")?,
            aspect_ratio_log2: self
                .read_u32()
                .context("Failed to read file aspectRatioLog2")?,
            tiles: self.read_u32().context("Failed to read file tiles")?,
            untiled_width: self
                .read_u32()
                .context("Failed to read file untiled_width")?,
            untiled_height: self
                .read_u32()
                .context("Failed to read file untiled_height")?,
            is_hires_tex: self.read_u8().context("Failed to read file is_hires_tex")?,
            size: self.read_u32().context("Failed to read filesize")?,
            data: Vec::new(),
        }))
    }

    /// Reads the content of the entry whose header was just read.
    pub fn read_content(&mut self, tex: &mut Texture) -> Result<()> {
        tex.data = self
            .read_bytes(tex.size)
            .context("Failed to read file content")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl<R: Read> CacheReader<R> {
        fn read_texture(&mut self) -> Result<Option<Texture>> {
            let Some(mut tex) = self.read_header()? else {
                return Ok(None);
            };
            self.read_content(&mut tex)?;
            Ok(Some(tex))
        }
    }

    fn entry(checksum: u64, format: u16, data: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&checksum.to_le_bytes());
        v.extend_from_slice(&2u32.to_le_bytes());
        v.extend_from_slice(&3u32.to_le_bytes());
        v.extend_from_slice(&format.to_le_bytes());
        for i in 4u32..10 {
            v.extend_from_slice(&i.to_le_bytes());
        }
        v.push(1);
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(data);
        v
    }

    #[test]
    fn reads_entry_fields() {
        let raw = entry(0x0102_0304_0506_0708, 0x8012, b"abc");
        let mut r = CacheReader::new(&raw[..]);
        let tex = r.read_texture().unwrap().unwrap();
        assert_eq!(
            tex,
            Texture {
                checksum: 0x0102_0304_0506_0708,
                width: 2,
                height: 3,
                format: 0x8012,
                small_lod_log2: 4,
                large_lod_log2: 5,
                aspect_ratio_log2: 6,
                tiles: 7,
                untiled_width: 8,
                untiled_height: 9,
                is_hires_tex: 1,
                size: 3,
                data: b"abc".to_vec(),
            }
        );
        assert_eq!(r.position(), raw.len() as u64);
        assert_eq!(r.read_texture().unwrap(), None);
    }

    #[test]
    fn reads_multiple_entries() {
        let mut raw = entry(1, 2, b"x");
        raw.extend(entry(2, 3, b"yz"));
        let mut r = CacheReader::new(&raw[..]);
        assert_eq!(r.read_texture().unwrap().unwrap().checksum, 1);
        assert_eq!(r.read_texture().unwrap().unwrap().data, b"yz");
        assert!(r.read_texture().unwrap().is_none());
    }

    #[test]
    fn reads_content_larger_than_chunk() {
        let data: Vec<u8> = (0..200_000u32).map(|i| i as u8).collect();
        let mut raw = entry(1, 2, &data);
        raw.extend(entry(2, 3, b"yz"));
        let mut r = CacheReader::new(&raw[..]);
        assert_eq!(r.read_texture().unwrap().unwrap().data, data);
        assert_eq!(r.read_texture().unwrap().unwrap().data, b"yz");
    }

    #[test]
    fn empty_stream_is_clean_end() {
        let mut r = CacheReader::new(&[][..]);
        assert_eq!(r.read_texture().unwrap(), None);
    }

    #[test]
    fn truncated_checksum_is_error() {
        let mut r = CacheReader::new(&[1u8, 2, 3][..]);
        let err = r.read_texture().unwrap_err();
        assert_eq!(
            err.to_string(),
            "Failed to read file checksum: File stream ended too early"
        );
    }

    #[test]
    fn truncated_header_is_error() {
        let raw = entry(1, 2, b"x");
        let mut r = CacheReader::new(&raw[..14]);
        let err = r.read_texture().unwrap_err();
        assert_eq!(
            err.to_string(),
            "Failed to read file height: File stream ended too early"
        );
    }

    #[test]
    fn truncated_content_is_error() {
        let raw = entry(1, 2, b"abcdef");
        let mut r = CacheReader::new(&raw[..raw.len() - 1]);
        let err = r.read_texture().unwrap_err();
        assert_eq!(
            err.to_string(),
            "Failed to read file content: File stream ended too early"
        );
    }

    #[test]
    fn huge_size_with_short_input_is_error() {
        let mut raw = entry(1, 2, b"abc");
        let len = raw.len();
        raw[len - 7..len - 3].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut r = CacheReader::new(&raw[..]);
        let mut tex = r.read_header().unwrap().unwrap();
        assert_eq!(tex.size, u32::MAX);
        let err = r.read_content(&mut tex).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Failed to read file content: File stream ended too early"
        );
        assert_eq!(r.position(), raw.len() as u64);
    }

    struct FailingReader<'a>(&'a [u8]);

    impl Read for FailingReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                return Err(std::io::Error::other("broken"));
            }
            self.0.read(buf)
        }
    }

    #[test]
    fn read_error_is_error() {
        let raw = entry(1, 2, b"abc");
        let mut r = CacheReader::new(FailingReader(&raw));
        r.read_texture().unwrap().unwrap();
        let err = r.read_header().unwrap_err();
        assert_eq!(
            err.to_string(),
            "Failed to read file checksum: Error while reading input: broken"
        );

        let mut r = CacheReader::new(FailingReader(&raw[..raw.len() - 1]));
        let mut tex = r.read_header().unwrap().unwrap();
        let err = r.read_content(&mut tex).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Failed to read file content: Error while reading input: broken"
        );
    }

    #[test]
    fn reads_little_endian() {
        let raw = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07];
        let mut r = CacheReader::new(&raw[..]);
        assert_eq!(r.read_u8().unwrap(), 0x01);
        assert_eq!(r.read_u16().unwrap(), 0x0302);
        assert_eq!(r.read_u32().unwrap(), 0x0706_0504);
        assert_eq!(r.position(), 7);
        assert!(r.read_u8().is_err());
    }
}
