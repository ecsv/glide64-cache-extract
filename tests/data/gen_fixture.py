#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>
"""Writes all_formats.bin, a texture cache with every supported format.

The expected tarballs were created with the C version (commit bd5b39f):

  glide64_cache_extract -p GAME -i all_formats.bin -o all_formats.tar
  glide64_cache_extract -p GAME -b -i all_formats.bin -o all_formats_v5.tar
"""

import random
import struct
import sys
import zlib

BPP = {0x2: 1, 0x3: 1, 0x4: 1, 0xA: 2, 0xB: 2, 0xC: 2, 0xD: 2, 0x12: 4}
DXT = {0x16: 1, 0x18: 2, 0x1A: 2}


def entry(checksum, width, height, fmt, data):
    header = struct.pack('<QIIHIIIIIIBI', checksum, width, height, fmt,
                         1, 2, 3, 4, 5, 6, 1, len(data))
    return header + data


def main():
    rnd = random.Random(64)
    out = struct.pack('<I', 0)
    checksum = 0x10
    for gz in (False, True):
        for fmt in list(BPP) + list(DXT):
            width, height = 5, 3
            if fmt in DXT:
                size = ((width + 3) & ~3) * ((height + 3) & ~3) * DXT[fmt]
            else:
                size = width * height * BPP[fmt]
            data = bytearray(rnd.getrandbits(8) for _ in range(size))
            if gz:
                fmt |= 0x8000
                data = zlib.compress(bytes(data))
            # Alternate between the "_all" and "_ciByRGBA" names.
            if checksum % 2:
                checksum |= 0xABCD0000 << 32
            out += entry(checksum, width, height, fmt, bytes(data))
            checksum = (checksum & 0xFFFFFFFF) + 1
    sys.stdout.buffer.write(out)


if __name__ == '__main__':
    main()
