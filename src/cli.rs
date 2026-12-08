// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

//! Command line options.

use crate::config::InputType;
use clap::{ArgAction, Parser};
use std::ffi::OsString;
use std::path::PathBuf;

/// Extract the content of a Glide64 texture cache to a tar archive of
/// Windows Bitmap and DirectDraw Surface files
//
// Option values may start with '-' and repeated options override earlier
// ones, like with getopt in the C version.
#[derive(Debug, Clone, Default, PartialEq, Eq, Parser)]
#[command(
    name = "glide64_cache_extract",
    args_override_self = true,
    infer_long_args = true
)]
pub struct Options {
    /// Use FILE as uncompressed input file (default: stdin)
    #[arg(short, long, value_name = "FILE", allow_hyphen_values = true)]
    pub input: Option<PathBuf>,

    /// Use FILE as output file (default: stdout)
    #[arg(short, long, value_name = "FILE", allow_hyphen_values = true)]
    pub output: Option<PathBuf>,

    /// Add prefix to each file
    #[arg(
        short,
        long,
        value_name = "NAME",
        default_value = "",
        hide_default_value = true,
        allow_hyphen_values = true
    )]
    pub prefix: OsString,

    /// Type of the input: hires or tex
    #[arg(
        short = 't',
        long = "type",
        value_name = "TYPE",
        value_enum,
        ignore_case = true,
        hide_possible_values = true
    )]
    pub input_type: Option<InputType>,

    /// Print extra information on stderr (repeat for more verbosity)
    #[arg(short, long, action = ArgAction::Count)]
    pub verbose: u8,

    /// Skip current file when a conversion error is detected
    #[arg(short = 'e', long)]
    pub ignore_error: bool,

    /// Use V5 Windows Bitmap files with ImageMagick compatible alpha channels
    #[arg(short, long)]
    pub bitmapv5: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use clap::error::ErrorKind;

    fn parse(args: &[&str]) -> Result<Options, clap::Error> {
        Options::try_parse_from(
            std::iter::once("glide64_cache_extract").chain(args.iter().copied()),
        )
    }

    fn opts(args: &[&str]) -> Options {
        parse(args).unwrap()
    }

    fn error(args: &[&str]) -> ErrorKind {
        parse(args).unwrap_err().kind()
    }

    #[test]
    fn command_is_valid() {
        Options::command().debug_assert();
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
                input_type: Some(InputType::Tex),
                ignore_error: true,
                bitmapv5: true,
                prefix: "PRE".into(),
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
        assert_eq!(o.prefix, "PRE");
        assert_eq!(o.input_type, Some(InputType::Hires));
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
                input_type: Some(InputType::Hires),
                ignore_error: true,
                bitmapv5: true,
                prefix: "PRE".into(),
                input: Some("in".into()),
                output: Some("out".into()),
            }
        );
    }

    #[test]
    fn type_does_not_set_prefix() {
        let o = opts(&["--type", "tex"]);
        assert_eq!(o.input_type, Some(InputType::Tex));
        assert!(o.prefix.is_empty());
    }

    #[test]
    fn abbreviated_long_options() {
        let o = opts(&["--v", "--ve", "--verb", "--pre=X", "--bit"]);
        assert_eq!(o.verbose, 3);
        assert_eq!(o.prefix, "X");
        assert!(o.bitmapv5);
        assert_eq!(error(&["--i", "x"]), ErrorKind::UnknownArgument);
    }

    #[test]
    fn last_value_wins() {
        let o = opts(&[
            "-p", "a", "-p", "b", "-o", "x", "-o", "y", "-ee", "-bb", "-vvv",
        ]);
        assert_eq!(o.prefix, "b");
        assert_eq!(o.output, Some("y".into()));
        assert!(o.ignore_error && o.bitmapv5);
        assert_eq!(o.verbose, 3);
    }

    #[test]
    fn help() {
        assert_eq!(error(&["-h"]), ErrorKind::DisplayHelp);
        assert_eq!(error(&["--help"]), ErrorKind::DisplayHelp);
        assert_eq!(error(&["-v", "--help", "-e"]), ErrorKind::DisplayHelp);
        assert_eq!(error(&["-V"]), ErrorKind::UnknownArgument);
    }

    #[test]
    fn short_and_long_help_are_equal() {
        let short = parse(&["-h"]).unwrap_err().to_string();
        let long = parse(&["--help"]).unwrap_err().to_string();
        assert_eq!(short, long);
    }

    #[test]
    fn attached_short_value_drops_equal_sign() {
        assert_eq!(opts(&["-p=X"]).prefix, "X");
        assert_eq!(opts(&["-p==X"]).prefix, "=X");
        assert_eq!(opts(&["-p", "=X"]).prefix, "=X");
    }

    #[test]
    fn errors() {
        assert_eq!(error(&["-x"]), ErrorKind::UnknownArgument);
        assert_eq!(error(&["--foo"]), ErrorKind::UnknownArgument);
        assert_eq!(opts(&["--"]), Options::default());
        assert_eq!(error(&["--", "x"]), ErrorKind::UnknownArgument);
        assert_eq!(error(&["-p"]), ErrorKind::InvalidValue);
        assert_eq!(error(&["--prefix"]), ErrorKind::InvalidValue);
        assert_eq!(error(&["--help=1"]), ErrorKind::TooManyValues);
        assert_eq!(error(&["-t", "foo"]), ErrorKind::InvalidValue);
        assert_eq!(error(&["-t", "unknown"]), ErrorKind::InvalidValue);
        assert_eq!(error(&["-i", ""]), ErrorKind::InvalidValue);
        assert_eq!(error(&["--output="]), ErrorKind::InvalidValue);
        assert_eq!(error(&["file"]), ErrorKind::UnknownArgument);
        assert_eq!(error(&["-"]), ErrorKind::UnknownArgument);
    }

    #[test]
    fn option_values_may_start_with_dash() {
        let o = opts(&["-p", "-v", "--output", "--x", "-i", "-"]);
        assert_eq!(o.prefix, "-v");
        assert_eq!(o.output, Some("--x".into()));
        assert_eq!(o.input, Some("-".into()));
        assert_eq!(o.verbose, 0);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_values() {
        use std::os::unix::ffi::OsStringExt;
        let args = vec![
            OsString::from("glide64_cache_extract"),
            OsString::from("-p"),
            OsString::from_vec(vec![0xff, b'a']),
            OsString::from_vec(vec![b'-', b'i', 0xfe]),
        ];
        let o = Options::try_parse_from(args).unwrap();
        assert_eq!(o.prefix, OsString::from_vec(vec![0xff, b'a']));
        assert_eq!(o.input, Some(PathBuf::from(OsString::from_vec(vec![0xfe]))));
    }
}
