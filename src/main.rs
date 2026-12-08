// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Example usage:
//! zcat MUPEN64PLUS.dat | glide64_cache_extract -vv -p MUPEN64PLUS > mupen64plus.tar

use clap::Parser;
use glide64_cache_extract::cli::Options;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::process::ExitCode;

/// Writes a diagnostic. A broken stderr must not abort the program.
fn report(msg: &str) {
    let _ = io::stderr().write_all(msg.as_bytes());
}

fn main() -> ExitCode {
    let opts = match Options::try_parse() {
        Ok(opts) => opts,
        Err(e) => {
            let _ = e.print();
            return if e.use_stderr() {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            };
        }
    };

    let input: Box<dyn Read> = match &opts.input {
        None => Box::new(io::stdin().lock()),
        Some(path) => match File::open(path) {
            Ok(f) => Box::new(BufReader::new(f)),
            Err(e) => {
                report(&format!(
                    "Could not open input file {}: {e}\n",
                    path.display()
                ));
                return ExitCode::from(1);
            }
        },
    };

    let output: Box<dyn Write> = match &opts.output {
        None => Box::new(io::stdout().lock()),
        Some(path) => match File::create(path) {
            Ok(f) => Box::new(f),
            Err(e) => {
                report(&format!(
                    "Could not open output file {}: {e}\n",
                    path.display()
                ));
                return ExitCode::from(1);
            }
        },
    };

    let show_offset = opts.input.is_some();
    let result = glide64_cache_extract::run(
        &opts,
        input,
        show_offset,
        BufWriter::new(output),
        &mut io::stderr().lock(),
    );

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            report(&format!("{e}\n"));
            ExitCode::from(2)
        }
    }
}
