// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Glide64 TexCache extraction tool for debugging.

pub mod cli;
pub mod config;
pub mod convert;
pub mod error;
pub mod input;
pub mod tar;
pub mod texture;

use crate::error::{Context, Error, Result};
use crate::input::CacheReader;
use crate::texture::Texture;
use std::io::{Read, Write};

/// Formats like C's "%#x": no prefix for zero.
pub struct CHex(pub u64);

impl std::fmt::Display for CHex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 == 0 {
            f.write_str("0")
        } else {
            write!(f, "{:#x}", self.0)
        }
    }
}

fn describe_texture(tex: &Texture) -> String {
    format!(
        "File header:\n\
         \tchecksum: 0x{:016X}\n\
         \twidth: {}\n\
         \theight: {}\n\
         \tformat: {}\n\
         \tsmallLodLog2: {}\n\
         \tlargeLodLog2: {}\n\
         \taspectRatioLog2: {}\n\
         \ttiles: {}\n\
         \tuntiled_width: {}\n\
         \tuntiled_height: {}\n\
         \tis_hires_tex: {}\n\
         \tsize: {}\n\n",
        tex.checksum,
        tex.width,
        tex.height,
        CHex(tex.format.into()),
        tex.small_lod_log2,
        tex.large_lod_log2,
        tex.aspect_ratio_log2,
        tex.tiles,
        tex.untiled_width,
        tex.untiled_height,
        tex.is_hires_tex,
        tex.size,
    )
}

/// Name of the file in the tarball, in the Glide64 hires texture style.
pub fn file_name(prefix: &[u8], checksum: u64, extension: &str) -> Vec<u8> {
    let low = checksum as u32;
    let high = (checksum >> 32) as u32;
    let suffix = if high != 0 {
        format!("#{low:08X}#3#0#{high:08X}_ciByRGBA.{extension}")
    } else {
        format!("#{low:08X}#3#0_all.{extension}")
    };

    let mut name = prefix.to_vec();
    name.extend_from_slice(suffix.as_bytes());
    name
}

/// Converts a texture cache read from `input` into a tarball on `output`.
/// Diagnostics are written to `log`. A failing log does not stop the
/// conversion.
pub fn run<R: Read, W: Write, L: Write>(
    opts: &cli::Options,
    input: R,
    show_offset: bool,
    mut output: W,
    log: &mut L,
) -> Result<()> {
    let mut reader = CacheReader::new(input);

    let config = reader.read_u32().context("Failed to read config header")?;
    if opts.verbose >= 1 {
        let _ = write!(log, "{}", config::describe(config, opts.input_type));
    }
    let unknown = config::unknown_bits(config, opts.input_type);
    if unknown != 0 {
        let _ = writeln!(
            log,
            "Warning: Unknown bits {unknown:#x} set in config field"
        );
    }

    loop {
        let offset = reader.position();
        let Some(mut tex) = reader.read_header()? else {
            break;
        };

        if opts.verbose >= 2 {
            if show_offset {
                let _ = writeln!(log, "Offset: {}", CHex(offset));
            }
            let _ = write!(log, "{}", describe_texture(&tex));
        }

        reader.read_content(&mut tex)?;

        let image = if tex.size == 0 {
            Err(Error::new("Invalid filesize"))
        } else {
            convert::prepare(&tex, opts.bitmapv5)
        };
        let image = match image.context("Failed to prepare file for export") {
            Ok(image) => image,
            Err(e) if opts.ignore_error => {
                let _ = writeln!(log, "{e}");
                continue;
            }
            Err(e) => return Err(e),
        };

        let name = file_name(
            opts.prefix.as_encoded_bytes(),
            tex.checksum,
            image.extension,
        );
        tar::write_entry(&mut output, &name, &image.data)
            .map_err(Error::from)
            .context("Could not write file content")?;
    }

    tar::write_end(&mut output)
        .and_then(|()| output.flush())
        .map_err(Error::from)
        .context("Failed to write EOF tar records")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(
            file_name(b"GAME", 0x0000_0000_dead_beef, "bmp"),
            b"GAME#DEADBEEF#3#0_all.bmp"
        );
        assert_eq!(
            file_name(b"", 0x0012_3456_0000_00ab, "dds"),
            b"#000000AB#3#0#00123456_ciByRGBA.dds"
        );
    }

    #[test]
    fn hex_like_c() {
        assert_eq!(CHex(0).to_string(), "0");
        assert_eq!(CHex(0x8012).to_string(), "0x8012");
    }

    #[test]
    fn texture_description() {
        let tex = Texture {
            checksum: 0x1234_5678_9abc_def0,
            width: 1,
            height: 2,
            format: 0,
            small_lod_log2: 3,
            large_lod_log2: 4,
            aspect_ratio_log2: 5,
            tiles: 6,
            untiled_width: 7,
            untiled_height: 8,
            is_hires_tex: 9,
            size: 10,
            data: Vec::new(),
        };
        assert_eq!(
            describe_texture(&tex),
            "File header:\n\
             \tchecksum: 0x123456789ABCDEF0\n\
             \twidth: 1\n\
             \theight: 2\n\
             \tformat: 0\n\
             \tsmallLodLog2: 3\n\
             \tlargeLodLog2: 4\n\
             \taspectRatioLog2: 5\n\
             \ttiles: 6\n\
             \tuntiled_width: 7\n\
             \tuntiled_height: 8\n\
             \tis_hires_tex: 9\n\
             \tsize: 10\n\
             \n"
        );
    }
}
