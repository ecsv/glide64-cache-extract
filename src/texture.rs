// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Texture formats and the in-memory representation of one cache entry.

pub const GR_TEXFMT_ALPHA_8: u16 = 0x2;
pub const GR_TEXFMT_INTENSITY_8: u16 = 0x3;
pub const GR_TEXFMT_ALPHA_INTENSITY_44: u16 = 0x4;
pub const GR_TEXFMT_P_8: u16 = 0x5;
pub const GR_TEXFMT_RGB_565: u16 = 0xa;
pub const GR_TEXFMT_ARGB_1555: u16 = 0xb;
pub const GR_TEXFMT_ARGB_4444: u16 = 0xc;
pub const GR_TEXFMT_ALPHA_INTENSITY_88: u16 = 0xd;
pub const GR_TEXFMT_ARGB_CMP_FXT1: u16 = 0x11;
pub const GR_TEXFMT_ARGB_8888: u16 = 0x12;
pub const GR_TEXFMT_ARGB_CMP_DXT1: u16 = 0x16;
pub const GR_TEXFMT_ARGB_CMP_DXT3: u16 = 0x18;
pub const GR_TEXFMT_ARGB_CMP_DXT5: u16 = 0x1a;
pub const GR_TEXFMT_GZ: u16 = 0x8000;

/// One texture entry as stored in the cache file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Texture {
    pub checksum: u64,
    pub width: u32,
    pub height: u32,
    pub format: u16,
    pub small_lod_log2: u32,
    pub large_lod_log2: u32,
    pub aspect_ratio_log2: u32,
    pub tiles: u32,
    pub untiled_width: u32,
    pub untiled_height: u32,
    pub is_hires_tex: u8,
    /// Size of the stored content, as given in the entry header.
    pub size: u32,
    pub data: Vec<u8>,
}
