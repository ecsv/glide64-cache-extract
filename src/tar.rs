// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Minimal writer for v7 tar archives.

use std::io::{self, Write};

pub const BLOCK_SIZE: usize = 512;

const NAME_LEN: usize = 100;
const MODE: std::ops::Range<usize> = 100..108;
const UID: std::ops::Range<usize> = 108..116;
const GID: std::ops::Range<usize> = 116..124;
const SIZE: std::ops::Range<usize> = 124..136;
const MTIME: std::ops::Range<usize> = 136..148;
const CHKSUM: std::ops::Range<usize> = 148..156;

/// Builds the header block of a regular file. Names longer than 99 bytes are
/// truncated.
pub fn header(name: &[u8], size: u32) -> [u8; BLOCK_SIZE] {
    let mut block = [0u8; BLOCK_SIZE];
    let name_len = name.len().min(NAME_LEN - 1);
    block[..name_len].copy_from_slice(&name[..name_len]);
    block[MODE][..7].copy_from_slice(b"0000644");
    block[UID][..7].copy_from_slice(b"0000000");
    block[GID][..7].copy_from_slice(b"0000000");
    block[SIZE][..11].copy_from_slice(format!("{size:011o}").as_bytes());
    block[MTIME][..11].copy_from_slice(b"00000000001");

    // The checksum is calculated with the checksum field set to spaces.
    block[CHKSUM].fill(b' ');
    let checksum: u32 = block.iter().map(|&b| u32::from(b)).sum();
    block[CHKSUM][..6].copy_from_slice(format!("{checksum:06o}").as_bytes());
    block[CHKSUM][6] = 0;

    block
}

fn padding(len: usize) -> usize {
    (BLOCK_SIZE - len % BLOCK_SIZE) % BLOCK_SIZE
}

/// Writes one regular file, padded to the tar block size. Data larger than
/// 4 GiB cannot be stored.
pub fn write_entry<W: Write>(out: &mut W, name: &[u8], data: &[u8]) -> io::Result<()> {
    let size = u32::try_from(data.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "file too large for tar"))?;
    out.write_all(&header(name, size))?;
    out.write_all(data)?;
    out.write_all(&[0u8; BLOCK_SIZE][..padding(data.len())])
}

/// Writes the two empty blocks which mark the end of the archive.
pub fn write_end<W: Write>(out: &mut W) -> io::Result<()> {
    out.write_all(&[0u8; 2 * BLOCK_SIZE])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_layout() {
        let h = header(b"foo.bmp", 1234);
        assert_eq!(&h[..8], b"foo.bmp\0");
        assert_eq!(&h[100..108], b"0000644\0");
        assert_eq!(&h[108..116], b"0000000\0");
        assert_eq!(&h[116..124], b"0000000\0");
        assert_eq!(&h[124..136], b"00000002322\0");
        assert_eq!(&h[136..148], b"00000000001\0");
        assert_eq!(h[156], 0);
        assert!(h[157..].iter().all(|&b| b == 0));

        let mut check = h;
        check[148..156].fill(b' ');
        let sum: u32 = check.iter().map(|&b| u32::from(b)).sum();
        assert_eq!(&h[148..156], format!("{sum:06o}\0 ").as_bytes());
    }

    #[test]
    fn long_name_is_truncated() {
        let name = [b'a'; 200];
        let h = header(&name, 0);
        assert!(h[..99].iter().all(|&b| b == b'a'));
        assert_eq!(h[99], 0);
    }

    #[test]
    fn max_size() {
        let h = header(b"x", u32::MAX);
        assert_eq!(&h[124..136], b"37777777777\0");
    }

    #[test]
    fn entry_is_padded() {
        for (len, total) in [(0, 512), (1, 1024), (511, 1024), (512, 1024), (513, 1536)] {
            let data = vec![0xaa; len];
            let mut out = Vec::new();
            write_entry(&mut out, b"x", &data).unwrap();
            assert_eq!(out.len(), total, "{len}");
            assert_eq!(&out[512..512 + len], &data[..]);
            assert!(out[512 + len..].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn end_marker() {
        let mut out = Vec::new();
        write_end(&mut out).unwrap();
        assert_eq!(out, vec![0u8; 1024]);
    }
}
