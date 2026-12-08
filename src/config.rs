// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Decoding of the config header at the start of a cache file.

use std::fmt::Write;

const COMPRESSION_MASK: u32 = 0x0000_f000;
const FXT1_COMPRESSION: u32 = 0x0000_1000;
const S3TC_COMPRESSION: u32 = 0x0000_3000;

const HIRESTEXTURES_MASK: u32 = 0x000f_0000;
const NO_HIRESTEXTURES: u32 = 0x0000_0000;
const RICE_HIRESTEXTURES: u32 = 0x0002_0000;

const COMPRESS_HIRESTEX: u32 = 0x0020_0000;
const TILE_HIRESTEX: u32 = 0x0400_0000;
const FORCE16BPP_HIRESTEX: u32 = 0x1000_0000;
const GZ_HIRESTEXCACHE: u32 = 0x0080_0000;
const LET_TEXARTISTS_FLY: u32 = 0x4000_0000;

const FILTER_MASK: u32 = 0x0000_00ff;
const NO_FILTER: u32 = 0x0000_0000;
const SMOOTH_FILTER_1: u32 = 0x0000_0001;
const SMOOTH_FILTER_2: u32 = 0x0000_0002;
const SMOOTH_FILTER_3: u32 = 0x0000_0003;
const SMOOTH_FILTER_4: u32 = 0x0000_0004;
const SHARP_FILTER_1: u32 = 0x0000_0010;
const SHARP_FILTER_2: u32 = 0x0000_0020;

const ENHANCEMENT_MASK: u32 = 0x0000_0f00;
const NO_ENHANCEMENT: u32 = 0x0000_0000;
const X2_ENHANCEMENT: u32 = 0x0000_0100;
const X2SAI_ENHANCEMENT: u32 = 0x0000_0200;
const HQ2X_ENHANCEMENT: u32 = 0x0000_0300;
const LQ2X_ENHANCEMENT: u32 = 0x0000_0400;
const HQ4X_ENHANCEMENT: u32 = 0x0000_0500;
const HQ2XS_ENHANCEMENT: u32 = 0x0000_0600;
const LQ2XS_ENHANCEMENT: u32 = 0x0000_0700;

const COMPRESS_TEX: u32 = 0x0010_0000;
const FORCE16BPP_TEX: u32 = 0x2000_0000;
const GZ_TEXCACHE: u32 = 0x0040_0000;

const HIRES_BITS: u32 = HIRESTEXTURES_MASK
    | COMPRESS_HIRESTEX
    | COMPRESSION_MASK
    | TILE_HIRESTEX
    | FORCE16BPP_HIRESTEX
    | GZ_HIRESTEXCACHE
    | LET_TEXARTISTS_FLY;
const TEX_BITS: u32 =
    FILTER_MASK | ENHANCEMENT_MASK | COMPRESS_TEX | COMPRESSION_MASK | FORCE16BPP_TEX | GZ_TEXCACHE;

const UNSUPPORTED: &str = "set to an unsupported format";

/// Kind of cache file, selects which config bits are valid. Without a
/// known kind, the bits of both kinds are valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum InputType {
    Hires,
    Tex,
}

fn valid_bits(input_type: Option<InputType>) -> u32 {
    match input_type {
        None => HIRES_BITS | TEX_BITS,
        Some(InputType::Hires) => HIRES_BITS,
        Some(InputType::Tex) => TEX_BITS,
    }
}

/// Config bits which are not known for the given input type.
pub fn unknown_bits(config: u32, input_type: Option<InputType>) -> u32 {
    config & !valid_bits(input_type)
}

fn bool_str(config: u32, bit: u32) -> &'static str {
    if config & bit != 0 { "True" } else { "False" }
}

/// Human readable description of the config header in Glide64 ini terms.
pub fn describe(config: u32, input_type: Option<InputType>) -> String {
    let testbits = valid_bits(input_type);
    let has = |bits: u32| testbits & bits == bits;
    let mut out = String::from("Config Header:\n");

    if has(HIRESTEXTURES_MASK) {
        let s = match config & HIRESTEXTURES_MASK {
            NO_HIRESTEXTURES => "0",
            RICE_HIRESTEXTURES => "1",
            _ => UNSUPPORTED,
        };
        writeln!(out, "\tghq_hirs: {s}").unwrap();
    }

    if has(COMPRESS_HIRESTEX) {
        writeln!(
            out,
            "\tghq_hirs_cmpr: {}",
            bool_str(config, COMPRESS_HIRESTEX)
        )
        .unwrap();
    }

    if has(COMPRESSION_MASK) && config & COMPRESS_HIRESTEX != 0 {
        let s = match config & COMPRESSION_MASK {
            FXT1_COMPRESSION => "1",
            S3TC_COMPRESSION => "0",
            _ => UNSUPPORTED,
        };
        writeln!(out, "\tghq_cmpr: {s}").unwrap();
    }

    for (bit, name) in [
        (TILE_HIRESTEX, "ghq_hirs_tile"),
        (FORCE16BPP_HIRESTEX, "ghq_hirs_f16bpp"),
        (GZ_HIRESTEXCACHE, "ghq_hirs_gz"),
        (LET_TEXARTISTS_FLY, "ghq_hirs_let_texartists_fly"),
    ] {
        if has(bit) {
            writeln!(out, "\t{name}: {}", bool_str(config, bit)).unwrap();
        }
    }

    if has(FILTER_MASK) {
        let s = match config & FILTER_MASK {
            NO_FILTER => "0",
            SMOOTH_FILTER_1 => "1",
            SMOOTH_FILTER_2 => "2",
            SMOOTH_FILTER_3 => "3",
            SMOOTH_FILTER_4 => "4",
            SHARP_FILTER_1 => "5",
            SHARP_FILTER_2 => "6",
            _ => UNSUPPORTED,
        };
        writeln!(out, "\tghq_fltr: {s}").unwrap();
    }

    if has(ENHANCEMENT_MASK) {
        let s = match config & ENHANCEMENT_MASK {
            NO_ENHANCEMENT => "0",
            X2_ENHANCEMENT => "2",
            X2SAI_ENHANCEMENT => "3",
            HQ2X_ENHANCEMENT => "4",
            HQ2XS_ENHANCEMENT => "5",
            LQ2X_ENHANCEMENT => "6",
            LQ2XS_ENHANCEMENT => "7",
            HQ4X_ENHANCEMENT => "8",
            _ => UNSUPPORTED,
        };
        writeln!(out, "\tghq_enht: {s}").unwrap();
    }

    for (bit, name) in [
        (COMPRESS_TEX, "ghq_enht_cmpr"),
        (FORCE16BPP_TEX, "ghq_enht_f16bpp"),
        (GZ_TEXCACHE, "ghq_enht_gz"),
    ] {
        if has(bit) {
            writeln!(out, "\t{name}: {}", bool_str(config, bit)).unwrap();
        }
    }

    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_bits_depend_on_type() {
        assert_eq!(unknown_bits(0, None), 0);
        assert_eq!(unknown_bits(0x8000_0000, None), 0x8000_0000);
        assert_eq!(
            unknown_bits(FILTER_MASK, Some(InputType::Hires)),
            FILTER_MASK
        );
        assert_eq!(unknown_bits(FILTER_MASK, Some(InputType::Tex)), 0);
        assert_eq!(
            unknown_bits(TILE_HIRESTEX, Some(InputType::Tex)),
            TILE_HIRESTEX
        );
        assert_eq!(unknown_bits(TILE_HIRESTEX, Some(InputType::Hires)), 0);
        assert_eq!(unknown_bits(COMPRESSION_MASK, Some(InputType::Hires)), 0);
        assert_eq!(unknown_bits(COMPRESSION_MASK, Some(InputType::Tex)), 0);
    }

    #[test]
    fn bits_like_c() {
        assert_eq!(unknown_bits(!0, None), 0x8b00_0000);
        assert_eq!(unknown_bits(!0, Some(InputType::Hires)), 0xab50_0fff);
        assert_eq!(unknown_bits(!0, Some(InputType::Tex)), 0xdfaf_0000);

        for (config, line) in [
            (0x0000_0000, "ghq_hirs: 0"),
            (0x0002_0000, "ghq_hirs: 1"),
            (0x0020_0000, "ghq_hirs_cmpr: True"),
            (0x0020_1000, "ghq_cmpr: 1"),
            (0x0020_3000, "ghq_cmpr: 0"),
            (0x0400_0000, "ghq_hirs_tile: True"),
            (0x1000_0000, "ghq_hirs_f16bpp: True"),
            (0x0080_0000, "ghq_hirs_gz: True"),
            (0x4000_0000, "ghq_hirs_let_texartists_fly: True"),
            (0x0000_0000, "ghq_fltr: 0"),
            (0x0000_0001, "ghq_fltr: 1"),
            (0x0000_0002, "ghq_fltr: 2"),
            (0x0000_0003, "ghq_fltr: 3"),
            (0x0000_0004, "ghq_fltr: 4"),
            (0x0000_0010, "ghq_fltr: 5"),
            (0x0000_0020, "ghq_fltr: 6"),
            (0x0000_0030, "ghq_fltr: set to an unsupported format"),
            (0x0000_0000, "ghq_enht: 0"),
            (0x0000_0100, "ghq_enht: 2"),
            (0x0000_0200, "ghq_enht: 3"),
            (0x0000_0300, "ghq_enht: 4"),
            (0x0000_0400, "ghq_enht: 6"),
            (0x0000_0500, "ghq_enht: 8"),
            (0x0000_0600, "ghq_enht: 5"),
            (0x0000_0700, "ghq_enht: 7"),
            (0x0010_0000, "ghq_enht_cmpr: True"),
            (0x2000_0000, "ghq_enht_f16bpp: True"),
            (0x0040_0000, "ghq_enht_gz: True"),
        ] {
            let s = describe(config, None);
            assert!(s.contains(&format!("\t{line}\n")), "{config:#x}: {s}");
        }
    }

    #[test]
    fn describe_hires() {
        let config = RICE_HIRESTEXTURES | COMPRESS_HIRESTEX | S3TC_COMPRESSION | GZ_HIRESTEXCACHE;
        assert_eq!(
            describe(config, Some(InputType::Hires)),
            "Config Header:\n\
             \tghq_hirs: 1\n\
             \tghq_hirs_cmpr: True\n\
             \tghq_cmpr: 0\n\
             \tghq_hirs_tile: False\n\
             \tghq_hirs_f16bpp: False\n\
             \tghq_hirs_gz: True\n\
             \tghq_hirs_let_texartists_fly: False\n\
             \n"
        );
    }

    #[test]
    fn describe_tex() {
        let config = SHARP_FILTER_2 | HQ4X_ENHANCEMENT | FORCE16BPP_TEX;
        assert_eq!(
            describe(config, Some(InputType::Tex)),
            "Config Header:\n\
             \tghq_fltr: 6\n\
             \tghq_enht: 8\n\
             \tghq_enht_cmpr: False\n\
             \tghq_enht_f16bpp: True\n\
             \tghq_enht_gz: False\n\
             \n"
        );
    }

    #[test]
    fn describe_unsupported_values() {
        let config = 0x0003_0000 | 0x5 | 0x800 | COMPRESS_HIRESTEX | 0x2000;
        let s = describe(config, None);
        assert!(s.contains("\tghq_hirs: set to an unsupported format\n"));
        assert!(s.contains("\tghq_cmpr: set to an unsupported format\n"));
        assert!(s.contains("\tghq_fltr: set to an unsupported format\n"));
        assert!(s.contains("\tghq_enht: set to an unsupported format\n"));
    }

    #[test]
    fn describe_compression_only_with_compressed_hires() {
        let s = describe(FXT1_COMPRESSION, None);
        assert!(!s.contains("ghq_cmpr"));
        let s = describe(FXT1_COMPRESSION | COMPRESS_HIRESTEX, None);
        assert!(s.contains("\tghq_cmpr: 1\n"));
    }

    #[test]
    fn describe_all_enhancements() {
        for (bits, value) in [
            (NO_ENHANCEMENT, "0"),
            (X2_ENHANCEMENT, "2"),
            (X2SAI_ENHANCEMENT, "3"),
            (HQ2X_ENHANCEMENT, "4"),
            (HQ2XS_ENHANCEMENT, "5"),
            (LQ2X_ENHANCEMENT, "6"),
            (LQ2XS_ENHANCEMENT, "7"),
            (HQ4X_ENHANCEMENT, "8"),
        ] {
            let s = describe(bits, Some(InputType::Tex));
            assert!(s.contains(&format!("\tghq_enht: {value}\n")), "{bits:#x}");
        }
    }
}
