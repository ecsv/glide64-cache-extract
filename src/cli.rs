// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! getopt_long compatible command line parsing.

use crate::config::InputType;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub verbose: u32,
    pub input_type: InputType,
    pub ignore_error: bool,
    pub bitmapv5: bool,
    pub prefix: Vec<u8>,
    pub input: Option<PathBuf>,
    pub output: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Run(Options),
}

#[derive(Clone, Copy)]
enum Opt {
    Verbose,
    Prefix,
    Type,
    Help,
    IgnoreError,
    Bitmapv5,
    Input,
    Output,
}

impl Opt {
    fn takes_value(self) -> bool {
        matches!(self, Opt::Prefix | Opt::Type | Opt::Input | Opt::Output)
    }
}

const LONG_OPTIONS: &[(&str, Opt)] = &[
    ("verbose", Opt::Verbose),
    ("prefix", Opt::Prefix),
    ("type", Opt::Type),
    ("help", Opt::Help),
    ("ignore-error", Opt::IgnoreError),
    ("bitmapv5", Opt::Bitmapv5),
    ("input", Opt::Input),
    ("output", Opt::Output),
];

fn short_option(c: u8) -> Option<Opt> {
    Some(match c {
        b'v' => Opt::Verbose,
        b'p' => Opt::Prefix,
        b't' => Opt::Type,
        b'h' => Opt::Help,
        b'e' => Opt::IgnoreError,
        b'b' => Opt::Bitmapv5,
        b'i' => Opt::Input,
        b'o' => Opt::Output,
        _ => return None,
    })
}

/// Finds a long option by its full name or by an unambiguous abbreviation.
fn long_option(name: &str) -> Result<(&'static str, Opt), String> {
    if let Some(&(full, opt)) = LONG_OPTIONS.iter().find(|(full, _)| *full == name) {
        return Ok((full, opt));
    }

    let mut matches = LONG_OPTIONS
        .iter()
        .filter(|(full, _)| full.starts_with(name));
    match (matches.next(), matches.next()) {
        (Some(&(full, opt)), None) if !name.is_empty() => Ok((full, opt)),
        (Some(_), Some(_)) => Err(format!("option '--{name}' is ambiguous")),
        _ => Err(format!("unrecognized option '--{name}'")),
    }
}

/// Returns the part of `arg` after the first `start` bytes.
fn os_suffix(arg: &OsStr, start: usize) -> OsString {
    let bytes = &arg.as_encoded_bytes()[start..];
    // SAFETY: Callers only split directly after an ASCII character, which is
    // a valid split point of the platform's encoding.
    unsafe { OsStr::from_encoded_bytes_unchecked(bytes) }.to_owned()
}

fn apply(opts: &mut Options, opt: Opt, value: Option<OsString>) -> Result<(), String> {
    match (opt, value) {
        (Opt::Verbose, None) => opts.verbose += 1,
        (Opt::IgnoreError, None) => opts.ignore_error = true,
        (Opt::Bitmapv5, None) => opts.bitmapv5 = true,
        (Opt::Prefix, Some(v)) => opts.prefix = v.into_encoded_bytes(),
        (Opt::Input, Some(v)) => opts.input = Some(v.into()),
        (Opt::Output, Some(v)) => opts.output = Some(v.into()),
        (Opt::Type, Some(v)) => {
            opts.input_type = match v.to_str().map(str::to_ascii_lowercase).as_deref() {
                Some("hires") => InputType::Hires,
                Some("tex") => InputType::Tex,
                _ => return Err(format!("Invalid type {}", v.to_string_lossy())),
            };
        }
        (Opt::Help, _) => unreachable!("--help is handled by parse()"),
        (_, value) => unreachable!("value {value:?} does not match option"),
    }
    Ok(())
}

/// Parses the arguments without the program name.
pub fn parse<I>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut opts = Options::default();
    let mut args = args.into_iter();

    while let Some(arg) = args.next() {
        let bytes = arg.as_encoded_bytes();

        if bytes == b"--" {
            if let Some(extra) = args.next() {
                return Err(format!("unexpected argument '{}'", extra.to_string_lossy()));
            }
            break;
        }

        if let Some(long) = bytes.strip_prefix(b"--") {
            let (name, inline) = match long.iter().position(|&b| b == b'=') {
                Some(eq) => (&long[..eq], Some(os_suffix(&arg, 2 + eq + 1))),
                None => (long, None),
            };
            let name = String::from_utf8_lossy(name);
            let (full, opt) = long_option(&name)?;

            let value = match (opt.takes_value(), inline) {
                (true, Some(v)) => Some(v),
                (true, None) => Some(
                    args.next()
                        .ok_or_else(|| format!("option '--{full}' requires an argument"))?,
                ),
                (false, Some(_)) => {
                    return Err(format!("option '--{full}' doesn't allow an argument"));
                }
                (false, None) => None,
            };
            if let Opt::Help = opt {
                return Ok(Command::Help);
            }
            apply(&mut opts, opt, value)?;
            continue;
        }

        if bytes.len() < 2 || bytes[0] != b'-' {
            return Err(format!("unexpected argument '{}'", arg.to_string_lossy()));
        }

        // Group of short options like "-vv" or "-pNAME".
        let mut pos = 1;
        while pos < bytes.len() {
            let c = bytes[pos];
            let opt = short_option(c)
                .ok_or_else(|| format!("invalid option -- '{}'", char::from(c).escape_default()))?;
            pos += 1;

            if let Opt::Help = opt {
                return Ok(Command::Help);
            }
            let value =
                if !opt.takes_value() {
                    None
                } else if pos < bytes.len() {
                    let v = os_suffix(&arg, pos);
                    pos = bytes.len();
                    Some(v)
                } else {
                    Some(args.next().ok_or_else(|| {
                        format!("option requires an argument -- '{}'", char::from(c))
                    })?)
                };
            apply(&mut opts, opt, value)?;
        }
    }

    Ok(Command::Run(opts))
}

pub fn usage(cmd: &str) -> String {
    format!(
        "Usage: {cmd} [options]

options:
\t -i,--input FILE                   Use FILE as uncompressed input file (default: stdin)
\t -o,--output FILE                  Use FILE as output file (default: stdout)
\t -p,--prefix NAME                  Add prefix to each file
\t -t,--type [hires|tex]             Type of the input
\t -v,--verbose                      Print extra information on stderr (repeat for more verbosity)
\t -e,--ignore-error                 Skip current file when an conversion error is detected
\t -b,--bitmapv5                     Use V5 Windows Bitmap files with ImageMagick compatible alpha channels
\t -h,--help                         Show this message and exit
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(OsString::from))
    }

    fn opts(args: &[&str]) -> Options {
        match run(args) {
            Ok(Command::Run(o)) => o,
            other => panic!("unexpected result {other:?}"),
        }
    }

    #[test]
    fn defaults() {
        assert_eq!(opts(&[]), Options::default());
    }

    #[test]
    fn short_options() {
        let o = opts(&[
            "-vv", "-p", "PRE", "-t", "TEX", "-e", "-b", "-i", "in", "-o", "out",
        ]);
        assert_eq!(
            o,
            Options {
                verbose: 2,
                input_type: InputType::Tex,
                ignore_error: true,
                bitmapv5: true,
                prefix: b"PRE".to_vec(),
                input: Some("in".into()),
                output: Some("out".into()),
            }
        );
    }

    #[test]
    fn grouped_short_options_with_value() {
        let o = opts(&["-vebpPRE", "-thires", "-iin"]);
        assert_eq!(o.verbose, 1);
        assert!(o.ignore_error && o.bitmapv5);
        assert_eq!(o.prefix, b"PRE");
        assert_eq!(o.input_type, InputType::Hires);
        assert_eq!(o.input, Some("in".into()));
    }

    #[test]
    fn long_options() {
        let o = opts(&[
            "--verbose",
            "--prefix",
            "PRE",
            "--type=hires",
            "--ignore-error",
            "--bitmapv5",
            "--input=in",
            "--output",
            "out",
        ]);
        assert_eq!(
            o,
            Options {
                verbose: 1,
                input_type: InputType::Hires,
                ignore_error: true,
                bitmapv5: true,
                prefix: b"PRE".to_vec(),
                input: Some("in".into()),
                output: Some("out".into()),
            }
        );
    }

    #[test]
    fn type_does_not_set_prefix() {
        let o = opts(&["--type", "tex"]);
        assert_eq!(o.input_type, InputType::Tex);
        assert!(o.prefix.is_empty());
    }

    #[test]
    fn abbreviated_long_options() {
        let o = opts(&["--verb", "--pre=X", "--bit"]);
        assert_eq!(o.verbose, 1);
        assert_eq!(o.prefix, b"X");
        assert!(o.bitmapv5);
        assert_eq!(run(&["--i", "x"]).unwrap_err(), "option '--i' is ambiguous");
    }

    #[test]
    fn last_value_wins() {
        let o = opts(&["-p", "a", "-p", "b", "-o", "x", "-o", "y"]);
        assert_eq!(o.prefix, b"b");
        assert_eq!(o.output, Some("y".into()));
    }

    #[test]
    fn help() {
        assert_eq!(run(&["-h"]), Ok(Command::Help));
        assert_eq!(run(&["--help"]), Ok(Command::Help));
        assert_eq!(run(&["-v", "--help", "-e"]), Ok(Command::Help));
        assert_eq!(run(&["-vh", "--bogus"]), Ok(Command::Help));
        assert_eq!(
            run(&["--bogus", "-h"]).unwrap_err(),
            "unrecognized option '--bogus'"
        );
    }

    #[test]
    fn errors() {
        assert_eq!(run(&["-x"]).unwrap_err(), "invalid option -- 'x'");
        assert_eq!(run(&["--foo"]).unwrap_err(), "unrecognized option '--foo'");
        assert_eq!(run(&["--"]), Ok(Command::Run(Options::default())));
        assert_eq!(run(&["--", "x"]).unwrap_err(), "unexpected argument 'x'");
        assert_eq!(
            run(&["-p"]).unwrap_err(),
            "option requires an argument -- 'p'"
        );
        assert_eq!(
            run(&["--prefix"]).unwrap_err(),
            "option '--prefix' requires an argument"
        );
        assert_eq!(
            run(&["--help=1"]).unwrap_err(),
            "option '--help' doesn't allow an argument"
        );
        assert_eq!(run(&["-t", "foo"]).unwrap_err(), "Invalid type foo");
        assert_eq!(run(&["file"]).unwrap_err(), "unexpected argument 'file'");
        assert_eq!(run(&["-"]).unwrap_err(), "unexpected argument '-'");
    }

    #[test]
    fn option_values_may_start_with_dash() {
        let o = opts(&["-p", "-v", "--output", "--x"]);
        assert_eq!(o.prefix, b"-v");
        assert_eq!(o.output, Some("--x".into()));
        assert_eq!(o.verbose, 0);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_values() {
        use std::os::unix::ffi::OsStringExt;
        let args = vec![
            OsString::from("-p"),
            OsString::from_vec(vec![0xff, b'a']),
            OsString::from_vec(vec![b'-', b'i', 0xfe]),
        ];
        let Ok(Command::Run(o)) = parse(args) else {
            panic!()
        };
        assert_eq!(o.prefix, [0xff, b'a']);
        assert_eq!(o.input, Some(PathBuf::from(OsString::from_vec(vec![0xfe]))));
    }
}
