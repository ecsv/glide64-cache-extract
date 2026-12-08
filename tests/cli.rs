// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: Sven Eckelmann <sven@narfation.org>

use flate2::{Compression, write::ZlibEncoder};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const ARGB_8888: u16 = 0x12;
const RGB_565: u16 = 0xa;
const DXT1: u16 = 0x16;
const P_8: u16 = 0x5;
const GZ: u16 = 0x8000;

fn entry(checksum: u64, width: u32, height: u32, format: u16, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&checksum.to_le_bytes());
    v.extend_from_slice(&width.to_le_bytes());
    v.extend_from_slice(&height.to_le_bytes());
    v.extend_from_slice(&format.to_le_bytes());
    v.extend_from_slice(&[0; 24]);
    v.push(0);
    v.extend_from_slice(&(data.len() as u32).to_le_bytes());
    v.extend_from_slice(data);
    v
}

fn cache(config: u32, entries: &[Vec<u8>]) -> Vec<u8> {
    let mut v = config.to_le_bytes().to_vec();
    for e in entries {
        v.extend_from_slice(e);
    }
    v
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

const BIN: &str = env!("CARGO_BIN_EXE_glide64_cache_extract");

fn run(args: &[&str], stdin: &[u8]) -> Output {
    run_cmd(Command::new(BIN).args(args).stderr(Stdio::piped()), stdin)
}

fn run_cmd(cmd: &mut Command, stdin: &[u8]) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    // The process may exit before it consumed all of stdin.
    let _ = pipe.write_all(stdin);
    drop(pipe);
    child.wait_with_output().unwrap()
}

fn stdout_ok(out: Output) -> Vec<u8> {
    assert!(out.status.success(), "{}", stderr(&out));
    out.stdout
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Splits a tarball into (name, content) pairs and checks its framing.
fn untar(tar: &[u8]) -> Vec<(String, Vec<u8>)> {
    assert_eq!(tar.len() % 512, 0);
    let mut files = Vec::new();
    let mut pos = 0;
    loop {
        let header = &tar[pos..pos + 512];
        if header.iter().all(|&b| b == 0) {
            assert_eq!(tar.len(), pos + 1024, "expected two EOF blocks");
            assert!(tar[pos..].iter().all(|&b| b == 0));
            return files;
        }

        let mut check = header.to_vec();
        check[148..156].fill(b' ');
        let sum: u32 = check.iter().map(|&b| u32::from(b)).sum();
        let stored = std::str::from_utf8(&header[148..154]).unwrap();
        assert_eq!(u32::from_str_radix(stored, 8).unwrap(), sum);

        let name_len = header[..100].iter().position(|&b| b == 0).unwrap();
        let name = String::from_utf8(header[..name_len].to_vec()).unwrap();
        let size = std::str::from_utf8(&header[124..135]).unwrap();
        let size = usize::from_str_radix(size, 8).unwrap();
        pos += 512;
        files.push((name, tar[pos..pos + size].to_vec()));
        pos += size.div_ceil(512) * 512;
    }
}

fn tmp_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

#[test]
fn empty_cache_gives_empty_tarball() {
    let out = run(&[], &cache(0, &[]));
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(out.stdout, vec![0; 1024]);
    assert_eq!(stderr(&out), "");
}

#[test]
fn extracts_bmp_and_dds() {
    let argb: Vec<u8> = (0..16).collect();
    let dxt1 = [0x55u8; 16];
    let input = cache(
        0,
        &[
            entry(0x1234_5678, 2, 2, ARGB_8888, &argb),
            entry(0xabcd_ef01_0000_0002, 4, 4, DXT1 | GZ, &zlib(&dxt1)),
            entry(3, 1, 1, RGB_565, &[0xe0, 0x07]),
        ],
    );
    let out = run(&["-p", "GAME"], &input);
    assert!(out.status.success(), "{}", stderr(&out));

    let files = untar(&out.stdout);
    let names: Vec<_> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "GAME#12345678#3#0_all.bmp",
            "GAME#00000002#3#0#ABCDEF01_ciByRGBA.dds",
            "GAME#00000003#3#0_all.bmp",
        ]
    );

    let bmp = &files[0].1;
    assert_eq!(&bmp[..2], b"BM");
    assert_eq!(&bmp[54..62], &argb[8..16]);
    assert_eq!(&bmp[62..], &argb[..8]);

    let dds = &files[1].1;
    assert_eq!(&dds[..4], b"DDS ");
    assert_eq!(&dds[84..88], b"DXT1");
    assert_eq!(&dds[128..], &dxt1);

    assert_eq!(&files[2].1[54..], &[0x00, 0xff, 0x00, 0xff]);
}

#[test]
fn bitmapv5_option() {
    let input = cache(0, &[entry(1, 1, 1, ARGB_8888, &[1, 2, 3, 4])]);
    let files = untar(&stdout_ok(run(&["--bitmapv5"], &input)));
    assert_eq!(files[0].1.len(), 138 + 4);
    let files = untar(&stdout_ok(run(&[], &input)));
    assert_eq!(files[0].1.len(), 54 + 4);
}

#[test]
fn conversion_error_aborts() {
    let input = cache(
        0,
        &[
            entry(1, 1, 1, ARGB_8888, &[1, 2, 3, 4]),
            entry(2, 1, 1, P_8, &[0]),
            entry(3, 1, 1, ARGB_8888, &[1, 2, 3, 4]),
        ],
    );
    let out = run(&[], &input);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Unsupported format GR_TEXFMT_P_8"));
}

#[test]
fn ignore_error_skips_file() {
    let input = cache(
        0,
        &[
            entry(1, 1, 1, ARGB_8888, &[1, 2, 3, 4]),
            entry(2, 1, 1, P_8, &[0]),
            entry(3, 2, 2, ARGB_8888, &[0; 3]),
            entry(4, 1, 1, ARGB_8888, &[]),
            entry(5, 1, 1, ARGB_8888, &[1, 2, 3, 4]),
        ],
    );
    let out = run(&["-e"], &input);
    assert!(out.status.success(), "{}", stderr(&out));
    let names: Vec<_> = untar(&out.stdout).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["#00000001#3#0_all.bmp", "#00000005#3#0_all.bmp"]);
    let err = stderr(&out);
    assert!(err.contains("Unsupported format GR_TEXFMT_P_8"));
    assert!(err.contains("Expected size of file is not the actual file size"));
    assert!(err.contains("Invalid filesize"));
}

#[test]
fn empty_entry_fails() {
    let input = cache(0, &[entry(1, 1, 1, ARGB_8888, &[])]);
    let out = run(&[], &input);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Invalid filesize"));
}

#[test]
fn truncated_input_fails() {
    let mut input = cache(0, &[entry(1, 1, 1, ARGB_8888, &[1, 2, 3, 4])]);
    input.pop();
    let out = run(&[], &input);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Failed to read file content"));

    let out = run(&[], &[0, 0]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Failed to read config header"));
}

#[test]
fn verbose_output() {
    let input = cache(0x0042_0000, &[entry(0xab, 1, 1, ARGB_8888, &[1, 2, 3, 4])]);
    let config = "Config Header:\n\
                  \tghq_hirs: 1\n\
                  \tghq_hirs_cmpr: False\n\
                  \tghq_hirs_tile: False\n\
                  \tghq_hirs_f16bpp: False\n\
                  \tghq_hirs_gz: False\n\
                  \tghq_hirs_let_texartists_fly: False\n\
                  \n";
    let warning = "Warning: Unknown bits 0x400000 set in config field\n";

    let out = run(&["--type", "hires"], &input);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), warning);

    let out = run(&["-v", "--type", "hires"], &input);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out), format!("{config}{warning}"));

    let out = run(&["-vv", "--type", "hires"], &input);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        stderr(&out),
        format!("{config}{warning}")
            + "File header:\n\
         \tchecksum: 0x00000000000000AB\n\
         \twidth: 1\n\
         \theight: 1\n\
         \tformat: 0x12\n\
         \tsmallLodLog2: 0\n\
         \tlargeLodLog2: 0\n\
         \taspectRatioLog2: 0\n\
         \ttiles: 0\n\
         \tuntiled_width: 0\n\
         \tuntiled_height: 0\n\
         \tis_hires_tex: 0\n\
         \tsize: 4\n\
         \n"
    );
}

#[test]
fn input_and_output_files() {
    let input = cache(0, &[entry(7, 1, 1, ARGB_8888, &[1, 2, 3, 4])]);
    let in_path = tmp_path("io-input.bin");
    let out_path = tmp_path("io-output.tar");
    std::fs::write(&in_path, &input).unwrap();

    let out = run(
        &[
            "-vv",
            "-i",
            in_path.to_str().unwrap(),
            "-o",
            out_path.to_str().unwrap(),
        ],
        &[],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).contains("Offset: 0x4\n"));

    let files = untar(&std::fs::read(&out_path).unwrap());
    assert_eq!(files[0].0, "#00000007#3#0_all.bmp");
}

#[test]
fn missing_input_file() {
    let path = tmp_path("does-not-exist.bin");
    let out = run(&["-i", path.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).contains("Could not open input file"));
}

#[test]
fn failed_run_keeps_output_file() {
    let input = tmp_path("does-not-exist.bin");
    let output = tmp_path("keep.tar");
    let (input, output_str) = (input.to_str().unwrap(), output.to_str().unwrap());
    for args in [
        &["-i", input, "-o", output_str][..],
        &["-o", output_str, "-h"],
        &["-o", output_str, "-x"],
    ] {
        std::fs::write(&output, b"keep").unwrap();
        run(args, &[]);
        assert_eq!(std::fs::read(&output).unwrap(), b"keep", "{args:?}");
    }
}

#[test]
fn missing_output_dir() {
    let path = tmp_path("no-such-dir/out.tar");
    let out = run(&["-o", path.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).contains("Could not open output file"));
}

#[test]
fn help_and_bad_options() {
    let out = run(&["--help"], &[]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Usage:"));
    assert!(out.stderr.is_empty());

    let out = run(&["-p"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(stderr(&out).contains("a value is required for '--prefix <NAME>'"));

    let out = run(&["--bogus"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("unexpected argument '--bogus' found"));
    assert!(out.stdout.is_empty());
    assert_eq!(stderr(&out).matches("Usage:").count(), 1);

    let out = run(&["-t", "foo"], &[]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("invalid value 'foo' for '--type <TYPE>'"));
}

#[cfg(unix)]
#[test]
fn read_error_fails() {
    let dir = tmp_path("read-error-dir");
    std::fs::create_dir_all(&dir).unwrap();
    let out = run(&["-i", dir.to_str().unwrap()], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Failed to read config header: Error while reading input"));
}

#[cfg(target_os = "linux")]
#[test]
fn write_error_fails() {
    let Ok(full) = std::fs::File::create("/dev/full") else {
        return;
    };
    let mut cmd = Command::new(BIN);
    cmd.stdout(full).stderr(Stdio::piped());
    let mut child = cmd.stdin(Stdio::piped()).spawn().unwrap();
    let _ = child
        .stdin
        .take()
        .unwrap()
        .write_all(&fixture("all_formats.bin"));
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Could not write file content"));
}

#[cfg(target_os = "linux")]
#[test]
fn final_flush_error_fails() {
    if !std::path::Path::new("/dev/full").exists() {
        return;
    }
    let out = run(&["-o", "/dev/full"], &[0; 4]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Failed to write EOF tar records"));
}

#[test]
fn system_tar_accepts_output() {
    let Ok(status) = Command::new("tar").arg("--version").output() else {
        return;
    };
    if !status.status.success() {
        return;
    }

    let input = cache(0, &[entry(9, 1, 1, ARGB_8888, &[1, 2, 3, 4])]);
    let tar_path = tmp_path("system-tar.tar");
    std::fs::write(&tar_path, run(&["-p", "x"], &input).stdout).unwrap();
    let out = Command::new("tar")
        .arg("tf")
        .arg(&tar_path)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "x#00000009#3#0_all.bmp\n"
    );
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(name),
    )
    .unwrap()
}

#[test]
fn output_matches_c_version() {
    let input = fixture("all_formats.bin");
    assert_eq!(
        stdout_ok(run(&["-p", "GAME"], &input)),
        fixture("all_formats.tar")
    );
    assert_eq!(
        stdout_ok(run(&["-p", "GAME", "-b"], &input)),
        fixture("all_formats_v5.tar")
    );
}

#[test]
fn header_of_truncated_entry_is_shown() {
    let mut input = cache(0, &[entry(0x77, 2, 2, ARGB_8888, &[0; 16])]);
    input.truncate(input.len() - 3);
    let out = run(&["-vv"], &input);
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains("\tchecksum: 0x0000000000000077\n"), "{err}");
    assert!(err.contains("\tsize: 16\n"), "{err}");
    assert!(err.ends_with("Failed to read file content: File stream ended too early\n"));
}

#[test]
fn trailing_garbage_fails() {
    let mut input = cache(0, &[entry(1, 1, 1, ARGB_8888, &[1, 2, 3, 4])]);
    input.extend_from_slice(&[1, 2, 3]);
    let out = run(&[], &input);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("Failed to read file checksum: File stream ended too early"));
}

#[test]
fn help_wins_over_later_errors() {
    let out = run(&["-h", "--bogus"], &[]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Usage:"));
}

/// Runs the binary with at most 256 MiB of address space.
#[cfg(target_os = "linux")]
fn run_limited(args: &[&str], stdin: &[u8]) -> Output {
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg("ulimit -v 262144 && exec \"$0\" \"$@\"")
        .arg(BIN)
        .args(args)
        .stderr(Stdio::piped());
    run_cmd(&mut cmd, stdin)
}

#[cfg(target_os = "linux")]
#[test]
fn huge_dimensions_do_not_allocate_upfront() {
    let input = cache(
        0,
        &[
            entry(1, 0x7fff, 0x7fff, ARGB_8888 | GZ, &zlib(&[1, 2, 3, 4])),
            entry(2, 1, 1, ARGB_8888, &[1, 2, 3, 4]),
        ],
    );
    let out = run_limited(&["-e"], &input);
    assert!(stderr(&out).contains("Decompressed file has wrong filesize"));
    let names: Vec<_> = untar(&stdout_ok(out)).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["#00000002#3#0_all.bmp"]);
}

#[cfg(target_os = "linux")]
#[test]
fn huge_size_does_not_allocate_upfront() {
    let mut input = cache(0, &[entry(1, 1, 1, ARGB_8888, &[1, 2, 3, 4])]);
    let len = input.len();
    input[len - 8..len - 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let out = run_limited(&[], &input);
    assert_eq!(out.status.code(), Some(2), "{}", stderr(&out));
    assert!(stderr(&out).contains("Failed to read file content: File stream ended too early"));
}

#[cfg(target_os = "linux")]
#[test]
fn broken_stderr_does_not_stop_conversion() {
    let input = fixture("all_formats.bin");
    let Ok(full) = std::fs::File::create("/dev/full") else {
        return;
    };
    let out = run_cmd(
        Command::new(BIN).args(["-vv", "-p", "GAME"]).stderr(full),
        &input,
    );
    assert!(out.status.success());
    assert_eq!(out.stdout, fixture("all_formats.tar"));
}
