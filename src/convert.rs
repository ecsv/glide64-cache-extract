// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Conversion of raw texture data to BMP or DDS files.

use crate::error::{Error, Result};
use crate::texture::*;
use flate2::{Decompress, FlushDecompress, Status};

/// A converted texture, ready to be stored in the tarball.
#[derive(Debug, PartialEq, Eq)]
pub struct Image {
    pub data: Vec<u8>,
    pub extension: &'static str,
}

const BMP_HEADER_SIZE: usize = 54;
const BMP_V5_HEADER_SIZE: usize = 138;
const DDS_HEADER_SIZE: usize = 128;

const DDSD_CAPS: u32 = 0x0000_0001;
const DDSD_HEIGHT: u32 = 0x0000_0002;
const DDSD_WIDTH: u32 = 0x0000_0004;
const DDSD_PIXELFORMAT: u32 = 0x0000_1000;
const DDSD_LINEARSIZE: u32 = 0x0008_0000;
const DDPF_FOURCC: u32 = 0x0000_0004;
const DDSCAPS_TEXTURE: u32 = 0x0000_1000;

fn out_of_memory() -> Error {
    Error::new("Could not allocate memory for the image")
}

/// Allocates without aborting the process when memory is exhausted.
fn alloc(capacity: usize) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(capacity)
        .map_err(|_| out_of_memory())?;
    Ok(buf)
}

fn unsupported(format: u16) -> Error {
    Error::new(format!("Unsupported format {}", crate::CHex(format.into())))
}

/// Rounds `x` up to a multiple of `mask + 1`, which must be a power of two.
fn align(x: u32, mask: u64) -> u64 {
    (u64::from(x) + mask) & !mask
}

/// Size of the uncompressed texture data in bytes, `None` for unknown formats.
/// Saturates at `u64::MAX`.
pub fn content_length(format: u16, width: u32, height: u32) -> Option<u64> {
    let pixels = u64::from(width) * u64::from(height);
    let len = match format & !GR_TEXFMT_GZ {
        GR_TEXFMT_ALPHA_8
        | GR_TEXFMT_INTENSITY_8
        | GR_TEXFMT_ALPHA_INTENSITY_44
        | GR_TEXFMT_P_8 => pixels,
        GR_TEXFMT_RGB_565
        | GR_TEXFMT_ARGB_1555
        | GR_TEXFMT_ARGB_4444
        | GR_TEXFMT_ALPHA_INTENSITY_88 => pixels.saturating_mul(2),
        GR_TEXFMT_ARGB_CMP_FXT1 => align(width, 7).saturating_mul(align(height, 3)) / 2,
        GR_TEXFMT_ARGB_8888 => pixels.saturating_mul(4),
        GR_TEXFMT_ARGB_CMP_DXT1 => align(width, 3).saturating_mul(align(height, 3)),
        GR_TEXFMT_ARGB_CMP_DXT3 | GR_TEXFMT_ARGB_CMP_DXT5 => align(width, 3)
            .saturating_mul(align(height, 3))
            .saturating_mul(2),
        _ => return None,
    };
    Some(len)
}

/// Inflates a zlib stream which must decompress to exactly `expected` bytes.
fn decompress(data: &[u8], expected: usize) -> Result<Vec<u8>> {
    let corrupt = || Error::new("Failure during decompressing");
    let wrong_size = || Error::new("Decompressed file has wrong filesize");
    // One byte more than expected is enough to detect an oversized stream.
    let limit = expected.saturating_add(1);
    let mut z = Decompress::new(true);
    let mut out = Vec::new();

    loop {
        // Grow with the actual output. The expected size comes from the
        // untrusted width and height and could be up to 4 GiB.
        if out.len() == out.capacity() {
            if out.len() >= limit {
                return Err(wrong_size());
            }
            out.try_reserve_exact(out.len().max(4096).min(limit - out.len()))
                .map_err(|_| out_of_memory())?;
        }

        let (total_in, total_out) = (z.total_in(), z.total_out());
        let status = z
            .decompress_vec(&data[total_in as usize..], &mut out, FlushDecompress::None)
            .map_err(|_| corrupt())?;
        if status == Status::StreamEnd {
            break;
        }
        // No progress although output space was left: the input is truncated.
        if z.total_in() == total_in && z.total_out() == total_out {
            return Err(corrupt());
        }
    }

    if out.len() != expected {
        return Err(wrong_size());
    }
    Ok(out)
}

fn expand_4(v: u32) -> u32 {
    (v << 4) | v
}

fn expand_5(v: u32) -> u32 {
    (v << 3) | (v >> 2)
}

fn expand_6(v: u32) -> u32 {
    (v << 2) | (v >> 4)
}

fn argb(a: u32, r: u32, g: u32, b: u32) -> u32 {
    (a << 24) | (r << 16) | (g << 8) | b
}

fn pixel_a8(raw: u32) -> u32 {
    argb(raw, raw, raw, raw)
}

fn pixel_a4i4(raw: u32) -> u32 {
    let i = expand_4(raw & 0xf);
    argb(expand_4(raw >> 4), i, i, i)
}

fn pixel_r5g6b5(raw: u32) -> u32 {
    argb(
        0xff,
        expand_5((raw >> 11) & 0x1f),
        expand_6((raw >> 5) & 0x3f),
        expand_5(raw & 0x1f),
    )
}

fn pixel_a1r5g5b5(raw: u32) -> u32 {
    argb(
        ((raw >> 15) & 0x1) * 0xff,
        expand_5((raw >> 10) & 0x1f),
        expand_5((raw >> 5) & 0x1f),
        expand_5(raw & 0x1f),
    )
}

fn pixel_a4r4g4b4(raw: u32) -> u32 {
    argb(
        expand_4((raw >> 12) & 0xf),
        expand_4((raw >> 8) & 0xf),
        expand_4((raw >> 4) & 0xf),
        expand_4(raw & 0xf),
    )
}

fn pixel_a8i8(raw: u32) -> u32 {
    let i = raw & 0xff;
    argb(raw >> 8, i, i, i)
}

fn put_u16(buf: &mut [u8], offset: usize, value: u16) {
    buf[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// Converts top-down 8, 16 or 32 bit little endian pixels to a bottom-up
/// 32 bit BMP file.
fn bmp(
    data: &[u8],
    width: u32,
    height: u32,
    bytes_per_pixel: usize,
    pixel: fn(u32) -> u32,
    bitmapv5: bool,
) -> Result<Vec<u8>> {
    let header_size = if bitmapv5 {
        BMP_V5_HEADER_SIZE
    } else {
        BMP_HEADER_SIZE
    };
    let image_size = data.len() / bytes_per_pixel * 4;
    let total = image_size
        .checked_add(header_size)
        .and_then(|total| u32::try_from(total).ok())
        .ok_or_else(|| Error::new("Too large texture for bmp export"))?;

    let mut out = alloc(total as usize)?;
    out.resize(header_size, 0);
    put_u16(&mut out, 0, 0x4d42); // "BM"
    put_u32(&mut out, 2, total);
    put_u32(&mut out, 10, header_size as u32);
    put_u32(&mut out, 14, (header_size - 14) as u32);
    put_u32(&mut out, 18, width);
    put_u32(&mut out, 22, height);
    put_u16(&mut out, 26, 1);
    put_u16(&mut out, 28, 32);
    put_u32(&mut out, 30, if bitmapv5 { 3 } else { 0 }); // BI_BITFIELDS / BI_RGB
    put_u32(&mut out, 34, image_size as u32);
    put_u32(&mut out, 38, 2835);
    put_u32(&mut out, 42, 2835);

    if bitmapv5 {
        put_u32(&mut out, 54, 0x00ff_0000);
        put_u32(&mut out, 58, 0x0000_ff00);
        put_u32(&mut out, 62, 0x0000_00ff);
        put_u32(&mut out, 66, 0xff00_0000);
        put_u32(&mut out, 70, 0x7352_4742); // LCS_sRGB
        // Endpoints and profile fields are ignored for LCS_sRGB.
        put_u32(&mut out, 82, 0xfc1e_b854);
        put_u32(&mut out, 94, 0xfc66_6666);
        put_u32(&mut out, 106, 0xff28_f5c4);
        put_u32(&mut out, 122, 4); // LCS_GM_IMAGES
        put_u32(&mut out, 126, 4);
        put_u32(&mut out, 130, 4);
    }

    // Empty data may come with width 0, which chunks_exact() rejects.
    // Non-empty data has width * height * 4 <= u32::MAX bytes, so the line
    // size cannot overflow.
    if !data.is_empty() {
        for line in data.chunks_exact(width as usize * bytes_per_pixel).rev() {
            for raw in line.chunks_exact(bytes_per_pixel) {
                let raw = match *raw {
                    [b] => u32::from(b),
                    [lo, hi] => u32::from(u16::from_le_bytes([lo, hi])),
                    [b0, b1, b2, b3] => u32::from_le_bytes([b0, b1, b2, b3]),
                    _ => unreachable!("only 8, 16 and 32 bit pixels are supported"),
                };
                out.extend_from_slice(&pixel(raw).to_le_bytes());
            }
        }
    }
    Ok(out)
}

/// Wraps S3TC compressed data in a DDS file.
fn dds(data: &[u8], width: u32, height: u32, format: u16) -> Result<Vec<u8>> {
    let fourcc: &[u8; 4] = match format {
        GR_TEXFMT_ARGB_CMP_DXT1 => b"DXT1",
        GR_TEXFMT_ARGB_CMP_DXT3 => b"DXT3",
        GR_TEXFMT_ARGB_CMP_DXT5 => b"DXT5",
        _ => unreachable!("dds() is only called for DXT formats"),
    };

    let total = data
        .len()
        .checked_add(DDS_HEADER_SIZE)
        .and_then(|total| u32::try_from(total).ok())
        .ok_or_else(|| Error::new("Too large texture for dds export"))?;

    let mut out = alloc(total as usize)?;
    out.resize(DDS_HEADER_SIZE, 0);
    out[0..4].copy_from_slice(b"DDS ");
    put_u32(&mut out, 4, 124);
    put_u32(
        &mut out,
        8,
        DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PIXELFORMAT | DDSD_LINEARSIZE,
    );
    put_u32(&mut out, 12, height);
    put_u32(&mut out, 16, width);
    put_u32(&mut out, 20, data.len() as u32);
    put_u32(&mut out, 28, 1);

    // DDS_PIXELFORMAT
    put_u32(&mut out, 76, 32);
    put_u32(&mut out, 80, DDPF_FOURCC);
    out[84..88].copy_from_slice(fourcc);
    put_u32(&mut out, 88, 24);
    put_u32(&mut out, 92, 0x00ff_0000);
    put_u32(&mut out, 96, 0x0000_ff00);
    put_u32(&mut out, 100, 0x0000_00ff);

    put_u32(&mut out, 108, DDSCAPS_TEXTURE);

    out.extend_from_slice(data);
    Ok(out)
}

/// How a texture format is stored: the BMP pixel size and converter, or
/// `None` for DDS.
type Output = Option<(usize, fn(u32) -> u32)>;

fn output(format: u16) -> Result<Output> {
    Ok(match format & !GR_TEXFMT_GZ {
        GR_TEXFMT_ALPHA_8 | GR_TEXFMT_INTENSITY_8 => Some((1, pixel_a8)),
        GR_TEXFMT_ALPHA_INTENSITY_44 => Some((1, pixel_a4i4)),
        GR_TEXFMT_RGB_565 => Some((2, pixel_r5g6b5)),
        GR_TEXFMT_ARGB_1555 => Some((2, pixel_a1r5g5b5)),
        GR_TEXFMT_ARGB_4444 => Some((2, pixel_a4r4g4b4)),
        GR_TEXFMT_ALPHA_INTENSITY_88 => Some((2, pixel_a8i8)),
        GR_TEXFMT_ARGB_8888 => Some((4, |raw| raw)),
        GR_TEXFMT_ARGB_CMP_DXT1 | GR_TEXFMT_ARGB_CMP_DXT3 | GR_TEXFMT_ARGB_CMP_DXT5 => None,
        GR_TEXFMT_P_8 => return Err(Error::new("Unsupported format GR_TEXFMT_P_8")),
        GR_TEXFMT_ARGB_CMP_FXT1 => {
            return Err(Error::new("Unsupported format GR_TEXFMT_ARGB_CMP_FXT1"));
        }
        _ => return Err(unsupported(format)),
    })
}

/// Decompresses and converts a texture to a BMP or DDS file.
pub fn prepare(tex: &Texture, bitmapv5: bool) -> Result<Image> {
    let expected =
        content_length(tex.format, tex.width, tex.height).ok_or_else(|| unsupported(tex.format))?;
    let output = output(tex.format)?;

    // Checked before decompressing, to avoid building huge buffers for an
    // image which cannot be stored anyway.
    let too_large = |ext| Error::new(format!("Too large texture for {ext} export"));
    match output {
        Some((bytes_per_pixel, _)) => {
            let header_size = if bitmapv5 {
                BMP_V5_HEADER_SIZE
            } else {
                BMP_HEADER_SIZE
            };
            let size = (expected / bytes_per_pixel as u64)
                .saturating_mul(4)
                .saturating_add(header_size as u64);
            if size > u64::from(u32::MAX) {
                return Err(too_large("bmp"));
            }
        }
        None if expected.saturating_add(DDS_HEADER_SIZE as u64) > u64::from(u32::MAX) => {
            return Err(too_large("dds"));
        }
        None => {}
    }
    let expected = expected as usize;

    let decompressed;
    let data: &[u8] = if tex.format & GR_TEXFMT_GZ != 0 {
        decompressed = decompress(&tex.data, expected)?;
        &decompressed
    } else {
        if tex.data.len() != expected {
            return Err(Error::new(
                "Expected size of file is not the actual file size",
            ));
        }
        &tex.data
    };

    let (w, h) = (tex.width, tex.height);
    Ok(match output {
        Some((bytes_per_pixel, pixel)) => Image {
            data: bmp(data, w, h, bytes_per_pixel, pixel, bitmapv5)?,
            extension: "bmp",
        },
        None => Image {
            data: dds(data, w, h, tex.format & !GR_TEXFMT_GZ)?,
            extension: "dds",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    fn tex(format: u16, width: u32, height: u32, data: &[u8]) -> Texture {
        Texture {
            format,
            width,
            height,
            data: data.to_vec(),
            ..Default::default()
        }
    }

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn u32_at(buf: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap())
    }

    #[test]
    fn content_lengths() {
        assert_eq!(content_length(GR_TEXFMT_ALPHA_8, 3, 5), Some(15));
        assert_eq!(content_length(GR_TEXFMT_P_8, 3, 5), Some(15));
        assert_eq!(content_length(GR_TEXFMT_RGB_565, 3, 5), Some(30));
        assert_eq!(content_length(GR_TEXFMT_ARGB_8888, 3, 5), Some(60));
        assert_eq!(
            content_length(GR_TEXFMT_ARGB_8888 | GR_TEXFMT_GZ, 3, 5),
            Some(60)
        );
        assert_eq!(
            content_length(GR_TEXFMT_ARGB_CMP_FXT1, 9, 5),
            Some(16 * 8 / 2)
        );
        assert_eq!(content_length(GR_TEXFMT_ARGB_CMP_DXT1, 5, 4), Some(8 * 4));
        assert_eq!(content_length(GR_TEXFMT_ARGB_CMP_DXT1, 4, 4), Some(16));
        assert_eq!(content_length(GR_TEXFMT_ARGB_CMP_DXT3, 4, 1), Some(32));
        assert_eq!(content_length(GR_TEXFMT_ARGB_CMP_DXT5, 4, 1), Some(32));
        assert_eq!(content_length(0x7, 4, 4), None);
    }

    #[test]
    fn content_length_does_not_overflow() {
        assert_eq!(
            content_length(GR_TEXFMT_ARGB_8888, u32::MAX, u32::MAX),
            Some(u64::MAX)
        );
        for format in [
            GR_TEXFMT_ARGB_CMP_FXT1,
            GR_TEXFMT_ARGB_CMP_DXT1,
            GR_TEXFMT_ARGB_CMP_DXT3,
        ] {
            assert!(content_length(format, u32::MAX, u32::MAX).unwrap() > u64::from(u32::MAX));
        }
        let t = tex(GR_TEXFMT_ARGB_8888, 0x10000, 0x4000, &[]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Too large texture for bmp export"
        );
    }

    #[test]
    fn too_large_before_decompressing() {
        // The 16 bit data still fits in 4 GiB, the BMP does not.
        let t = tex(
            GR_TEXFMT_RGB_565 | GR_TEXFMT_GZ,
            0x8000,
            0x8000,
            b"not zlib",
        );
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Too large texture for bmp export"
        );

        // 32 * 0x1ffffff pixels fit in a BMP with V3 header, but not with V5.
        let t = tex(
            GR_TEXFMT_ALPHA_8 | GR_TEXFMT_GZ,
            32,
            0x1ff_ffff,
            b"not zlib",
        );
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Failure during decompressing"
        );
        assert_eq!(
            prepare(&t, true).unwrap_err().to_string(),
            "Too large texture for bmp export"
        );

        let t = tex(
            GR_TEXFMT_ARGB_CMP_DXT5 | GR_TEXFMT_GZ,
            0x10000,
            0x8000,
            b"x",
        );
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Too large texture for dds export"
        );
        let t = tex(GR_TEXFMT_ARGB_8888, u32::MAX, u32::MAX, &[]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Too large texture for bmp export"
        );
    }

    #[test]
    fn alloc_failure_is_an_error() {
        assert_eq!(
            alloc(usize::MAX).unwrap_err().to_string(),
            "Could not allocate memory for the image"
        );
        assert!(alloc(16).unwrap().capacity() >= 16);
    }

    #[test]
    fn pixel_conversions() {
        assert_eq!(pixel_a8(0x5a), 0x5a5a_5a5a);
        assert_eq!(pixel_a4i4(0x3c), 0x33cc_cccc);
        assert_eq!(pixel_r5g6b5(0xffff), 0xffff_ffff);
        assert_eq!(pixel_r5g6b5(0x0000), 0xff00_0000);
        assert_eq!(pixel_r5g6b5(0xf800), 0xffff_0000);
        assert_eq!(pixel_r5g6b5(0x07e0), 0xff00_ff00);
        assert_eq!(pixel_r5g6b5(0x001f), 0xff00_00ff);
        assert_eq!(pixel_r5g6b5(0x8410), 0xff84_8284);
        assert_eq!(pixel_a1r5g5b5(0x8000), 0xff00_0000);
        assert_eq!(pixel_a1r5g5b5(0x7fff), 0x00ff_ffff);
        assert_eq!(pixel_a1r5g5b5(0x4210), 0x0084_8484);
        assert_eq!(pixel_a4r4g4b4(0x1234), 0x1122_3344);
        assert_eq!(pixel_a4r4g4b4(0xffff), 0xffff_ffff);
        assert_eq!(pixel_a8i8(0x12ab), 0x12ab_abab);
    }

    #[test]
    fn pixels_are_little_endian() {
        let t = tex(GR_TEXFMT_RGB_565, 2, 1, &[0x1f, 0x00, 0x00, 0xf8]);
        let d = prepare(&t, false).unwrap().data;
        assert_eq!(d[54..], [0xff, 0x00, 0x00, 0xff, 0x00, 0x00, 0xff, 0xff]);

        let t = tex(GR_TEXFMT_ARGB_8888, 1, 1, &[1, 2, 3, 4]);
        assert_eq!(prepare(&t, false).unwrap().data[54..], [1, 2, 3, 4]);
    }

    #[test]
    fn bmp_v3_header_and_flip() {
        // 1x2 image, top row 0x11.., bottom row 0x22..
        let t = tex(
            GR_TEXFMT_ARGB_8888,
            1,
            2,
            &[0x11, 0x11, 0x11, 0x11, 0x22, 0x22, 0x22, 0x22],
        );
        let img = prepare(&t, false).unwrap();
        assert_eq!(img.extension, "bmp");
        let d = &img.data;
        assert_eq!(d.len(), 54 + 8);
        assert_eq!(&d[0..2], b"BM");
        assert_eq!(u32_at(d, 2), 62);
        assert_eq!(u32_at(d, 6), 0);
        assert_eq!(u32_at(d, 10), 54);
        assert_eq!(u32_at(d, 14), 40);
        assert_eq!(u32_at(d, 18), 1);
        assert_eq!(u32_at(d, 22), 2);
        assert_eq!(&d[26..30], &[1, 0, 32, 0]);
        assert_eq!(u32_at(d, 30), 0);
        assert_eq!(u32_at(d, 34), 8);
        assert_eq!(u32_at(d, 38), 2835);
        assert_eq!(u32_at(d, 42), 2835);
        assert_eq!(u32_at(d, 46), 0);
        assert_eq!(u32_at(d, 50), 0);
        assert_eq!(&d[54..], &[0x22, 0x22, 0x22, 0x22, 0x11, 0x11, 0x11, 0x11]);
    }

    #[test]
    fn zero_dimensions() {
        for (width, height) in [(0, 5), (5, 0), (0, 0)] {
            for format in [GR_TEXFMT_ARGB_8888, GR_TEXFMT_ALPHA_8] {
                let t = tex(format | GR_TEXFMT_GZ, width, height, &zlib(&[]));
                let d = prepare(&t, false).unwrap().data;
                assert_eq!(d.len(), 54);
                assert_eq!(u32_at(&d, 18), width);
                assert_eq!(u32_at(&d, 22), height);
            }
            let t = tex(
                GR_TEXFMT_ARGB_CMP_DXT1 | GR_TEXFMT_GZ,
                width,
                height,
                &zlib(&[]),
            );
            assert_eq!(prepare(&t, false).unwrap().data.len(), 128);
        }
    }

    #[test]
    fn bmp_v5_header() {
        let t = tex(GR_TEXFMT_ARGB_8888, 1, 1, &[1, 2, 3, 4]);
        let d = prepare(&t, true).unwrap().data;
        assert_eq!(d.len(), 138 + 4);
        assert_eq!(u32_at(&d, 2), 142);
        assert_eq!(u32_at(&d, 10), 138);
        assert_eq!(u32_at(&d, 14), 124);
        assert_eq!(u32_at(&d, 30), 3);
        assert_eq!(u32_at(&d, 34), 4);
        assert_eq!(u32_at(&d, 54), 0x00ff_0000);
        assert_eq!(u32_at(&d, 58), 0x0000_ff00);
        assert_eq!(u32_at(&d, 62), 0x0000_00ff);
        assert_eq!(u32_at(&d, 66), 0xff00_0000);
        assert_eq!(&d[70..74], b"BGRs");
        assert_eq!(u32_at(&d, 82), 0xfc1e_b854);
        assert_eq!(u32_at(&d, 94), 0xfc66_6666);
        assert_eq!(u32_at(&d, 106), 0xff28_f5c4);
        assert_eq!(u32_at(&d, 110), 0);
        assert_eq!(u32_at(&d, 118), 0);
        assert_eq!(u32_at(&d, 122), 4);
        assert_eq!(u32_at(&d, 126), 4);
        assert_eq!(u32_at(&d, 130), 4);
        assert_eq!(u32_at(&d, 134), 0);
        assert_eq!(&d[138..], &[1, 2, 3, 4]);
    }

    #[test]
    fn small_formats_become_bmp() {
        let t = tex(GR_TEXFMT_RGB_565, 2, 1, &[0x00, 0xf8, 0x1f, 0x00]);
        let img = prepare(&t, false).unwrap();
        assert_eq!(img.extension, "bmp");
        assert_eq!(&img.data[54..], &[0, 0, 0xff, 0xff, 0xff, 0, 0, 0xff]);

        for (format, data, pixel) in [
            (GR_TEXFMT_ALPHA_8, &[0x80][..], [0x80, 0x80, 0x80, 0x80]),
            (GR_TEXFMT_INTENSITY_8, &[0x7f][..], [0x7f, 0x7f, 0x7f, 0x7f]),
            (
                GR_TEXFMT_ALPHA_INTENSITY_44,
                &[0x9a][..],
                [0xaa, 0xaa, 0xaa, 0x99],
            ),
            (
                GR_TEXFMT_ARGB_1555,
                &[0x10, 0xc2][..],
                [0x84, 0x84, 0x84, 0xff],
            ),
            (
                GR_TEXFMT_ARGB_4444,
                &[0x34, 0x12][..],
                [0x44, 0x33, 0x22, 0x11],
            ),
            (
                GR_TEXFMT_ALPHA_INTENSITY_88,
                &[0x80, 0x40][..],
                [0x80, 0x80, 0x80, 0x40],
            ),
        ] {
            let img = prepare(&tex(format, 1, 1, data), false).unwrap();
            assert_eq!(img.extension, "bmp");
            assert_eq!(img.data[54..], pixel, "{format:#x}");
        }
    }

    #[test]
    fn dxt_becomes_dds() {
        for (format, fourcc) in [
            (GR_TEXFMT_ARGB_CMP_DXT1, b"DXT1"),
            (GR_TEXFMT_ARGB_CMP_DXT3, b"DXT3"),
            (GR_TEXFMT_ARGB_CMP_DXT5, b"DXT5"),
        ] {
            let len = content_length(format, 5, 3).unwrap() as usize;
            let data: Vec<u8> = (0..len).map(|i| i as u8).collect();
            let img = prepare(&tex(format, 5, 3, &data), false).unwrap();
            assert_eq!(img.extension, "dds");
            let d = &img.data;
            assert_eq!(d.len(), 128 + len);
            assert_eq!(&d[0..4], b"DDS ");
            assert_eq!(u32_at(d, 4), 124);
            assert_eq!(u32_at(d, 8), 0x0008_1007);
            assert_eq!(u32_at(d, 12), 3);
            assert_eq!(u32_at(d, 16), 5);
            assert_eq!(u32_at(d, 20), len as u32);
            assert_eq!(u32_at(d, 24), 0);
            assert_eq!(u32_at(d, 28), 1);
            assert!(d[32..76].iter().all(|&b| b == 0));
            assert_eq!(u32_at(d, 76), 32);
            assert_eq!(u32_at(d, 80), 4);
            assert_eq!(&d[84..88], fourcc);
            assert_eq!(u32_at(d, 88), 24);
            assert_eq!(u32_at(d, 92), 0x00ff_0000);
            assert_eq!(u32_at(d, 96), 0x0000_ff00);
            assert_eq!(u32_at(d, 100), 0x0000_00ff);
            assert_eq!(u32_at(d, 104), 0);
            assert_eq!(u32_at(d, 108), 0x1000);
            assert!(d[112..128].iter().all(|&b| b == 0));
            assert_eq!(&d[128..], &data[..]);
        }
    }

    #[test]
    fn gz_texture_is_decompressed() {
        let raw = [9u8, 8, 7, 6, 5, 4, 3, 2];
        let t = tex(GR_TEXFMT_ARGB_8888 | GR_TEXFMT_GZ, 2, 1, &zlib(&raw));
        let img = prepare(&t, false).unwrap();
        assert_eq!(&img.data[54..], &raw);
    }

    #[test]
    fn gz_wrong_size_is_rejected() {
        let t = tex(GR_TEXFMT_ARGB_8888 | GR_TEXFMT_GZ, 1, 1, &zlib(&[1, 2, 3]));
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Decompressed file has wrong filesize"
        );
        for len in [5, 8192] {
            let t = tex(
                GR_TEXFMT_ARGB_8888 | GR_TEXFMT_GZ,
                1,
                1,
                &zlib(&vec![0; len]),
            );
            assert_eq!(
                prepare(&t, false).unwrap_err().to_string(),
                "Decompressed file has wrong filesize"
            );
        }
    }

    #[test]
    fn gz_large_texture_is_decompressed() {
        let raw: Vec<u8> = (0..64 * 64 * 4).map(|i| (i * 7 % 251) as u8).collect();
        assert_eq!(decompress(&zlib(&raw), raw.len()).unwrap(), raw);

        let mut z = zlib(&raw);
        z.truncate(z.len() / 2);
        assert_eq!(
            decompress(&z, raw.len()).unwrap_err().to_string(),
            "Failure during decompressing"
        );
    }

    #[test]
    fn gz_trailing_data_is_ignored() {
        let mut z = zlib(&[1, 2, 3, 4]);
        z.extend_from_slice(b"trailing");
        assert_eq!(decompress(&z, 4).unwrap(), [1, 2, 3, 4]);
    }

    #[test]
    fn gz_short_stream_for_huge_texture_is_rejected() {
        let out = decompress(&zlib(&[1, 2, 3, 4]), u32::MAX as usize);
        assert_eq!(
            out.unwrap_err().to_string(),
            "Decompressed file has wrong filesize"
        );
    }

    #[test]
    fn gz_corrupt_is_rejected() {
        let mut z = zlib(&[1, 2, 3, 4]);
        z.truncate(z.len() - 3);
        let t = tex(GR_TEXFMT_ARGB_8888 | GR_TEXFMT_GZ, 1, 1, &z);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Failure during decompressing"
        );
        let t = tex(GR_TEXFMT_ARGB_8888 | GR_TEXFMT_GZ, 1, 1, b"garbage");
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Failure during decompressing"
        );

        // Two matches with distance 1 at the start of the output.
        let far = [
            0x78, 0x9c, 0x83, 0x01, 0x18, 0x00, 0x00, 0x00, 0x10, 0x00, 0x01,
        ];
        let t = tex(GR_TEXFMT_ARGB_8888 | GR_TEXFMT_GZ, 2, 2, &far);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Failure during decompressing"
        );
    }

    #[test]
    fn wrong_size_is_rejected() {
        let t = tex(GR_TEXFMT_ARGB_8888, 2, 2, &[0; 15]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Expected size of file is not the actual file size"
        );
        let t = tex(GR_TEXFMT_ARGB_8888, 2, 2, &[0; 17]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Expected size of file is not the actual file size"
        );
    }

    #[test]
    fn unsupported_formats() {
        let t = tex(0, 1, 1, &[0]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Unsupported format 0"
        );
        let t = tex(GR_TEXFMT_P_8, 1, 1, &[0]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Unsupported format GR_TEXFMT_P_8"
        );
        let t = tex(GR_TEXFMT_ARGB_CMP_FXT1, 8, 4, &[0; 16]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Unsupported format GR_TEXFMT_ARGB_CMP_FXT1"
        );
        let t = tex(0x7, 1, 1, &[0]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Unsupported format 0x7"
        );
        let t = tex(0x7 | GR_TEXFMT_GZ, 1, 1, &[0]);
        assert_eq!(
            prepare(&t, false).unwrap_err().to_string(),
            "Unsupported format 0x8007"
        );
    }
}
