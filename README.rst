.. SPDX-License-Identifier: GPL-3.0-or-later
.. SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

=====================
glide64_cache_extract
=====================

glide64_cache_extract is a debugging tool used to extract the content of a
Glide64 texture cache and to show extra information about the content.

BUILD
=====

glide64_cache_extract is written in Rust and can be built and installed
using cargo::

  $ cargo build --release
  $ cargo install --locked --path .

USAGE
=====

The uncompressed texture cache has to be given to glide64_cache_extract using
stdin. The compressed files are usually named ``*_HIRESTEXTURES.dat`` and
``*_MEMORYCACHE.dat``. The result is a v7 tarball written to stdout.

The input and output files can also be specified using --input and --output. The
input will not be extracted (can be done using gunzip).

Extra information about the content and errors are printed on stderr::

  $ zcat MUPEN64PLUS.dat | glide64_cache_extract -vv --bitmapv5 \
    --prefix MUPEN64PLUS | tar x
  $ for i in *.bmp; do convert -strip -define png:format=png32 \
    -define png:compression-level=9  "${i}" "${i%.bmp}.png"; done
  $ rm *.bmp

The output files don't follow the Rice hires texture naming scheme correctly.
But they should be compatible with Glide64.

More information about the parameters can be requested using::

  $ glide64_cache_extract --help

CONTRIBUTING
============

Patches can be sent to the author. A quick check can be done using::

  $ cargo fmt --check
  $ cargo clippy --all-targets -- -D warnings
  $ cargo test
  $ reuse lint
