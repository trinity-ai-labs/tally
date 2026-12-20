//! Process-level checks of the binary's I/O, error and exit-code policy.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

fn dir(case: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("cli-{case}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn run(cwd: &Path, args: &[&str], stdin: &[u8]) -> (String, String, i32) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tally"))
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut si = child.stdin.take().unwrap();
    let data = stdin.to_vec();
    let w = thread::spawn(move || {
        let _ = si.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    w.join().unwrap();
    (
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
        out.status.code().unwrap(),
    )
}

fn fixtures(case: &str) -> PathBuf {
    let d = dir(case);
    fs::write(d.join("h.txt"), "hello world\n").unwrap();
    fs::write(d.join("a.txt"), "ab cd\nef\n").unwrap();
    d
}

#[test]
fn single_file_unpadded() {
    let d = fixtures("single");
    assert_eq!(
        run(&d, &["h.txt"], b""),
        ("1 2 12 h.txt\n".into(), "".into(), 0)
    );
}

#[test]
fn multiple_files_with_total() {
    let d = fixtures("multi");
    let (o, e, c) = run(&d, &["a.txt", "h.txt"], b"");
    assert_eq!(o, " 2  3  9 a.txt\n 1  2 12 h.txt\n 3  5 21 total\n");
    assert_eq!((e.as_str(), c), ("", 0));
}

#[test]
fn stdin_without_operands() {
    let d = fixtures("stdin");
    assert_eq!(
        run(&d, &[], b"hello world\n"),
        ("1 2 12\n".into(), "".into(), 0)
    );
}

#[test]
fn dash_reads_stdin_among_files() {
    let d = fixtures("dash");
    let (o, _, c) = run(&d, &["h.txt", "-"], b"x\n");
    assert_eq!(o, " 1  2 12 h.txt\n 1  1  2 -\n 2  3 14 total\n");
    assert_eq!(c, 0);
}

#[test]
fn bytes_flag() {
    let d = fixtures("bytes");
    assert_eq!(run(&d, &["--bytes", "h.txt"], b"").0, "1 2 12 12 h.txt\n");
}

#[test]
fn json_output() {
    let d = fixtures("json");
    let (o, _, c) = run(&d, &["--json", "h.txt"], b"");
    assert_eq!(
        o,
        "{\"files\":[{\"name\":\"h.txt\",\"lines\":1,\"words\":2,\"chars\":12}],\"total\":{\"lines\":1,\"words\":2,\"chars\":12}}\n"
    );
    assert_eq!(c, 0);
}

#[test]
fn json_with_missing_file() {
    let d = fixtures("jsonmiss");
    let (o, e, c) = run(&d, &["--json", "--bytes", "a.txt", "missing.txt"], b"");
    assert_eq!(
        o,
        "{\"files\":[{\"name\":\"a.txt\",\"lines\":2,\"words\":3,\"chars\":9,\"bytes\":9},{\"name\":\"missing.txt\",\"error\":\"No such file or directory\"}],\"total\":{\"lines\":2,\"words\":3,\"chars\":9,\"bytes\":9}}\n"
    );
    assert_eq!(e, "tally: missing.txt: No such file or directory\n");
    assert_eq!(c, 1);
}

#[test]
fn text_missing_file_continues() {
    let d = fixtures("textmiss");
    let (o, e, c) = run(&d, &["a.txt", "missing.txt"], b"");
    assert_eq!(o, "2 3 9 a.txt\n2 3 9 total\n");
    assert_eq!(e, "tally: missing.txt: No such file or directory\n");
    assert_eq!(c, 1);
}

#[test]
fn directory_operand() {
    let d = fixtures("dirop");
    fs::create_dir(d.join("sub")).unwrap();
    let (o, e, c) = run(&d, &["sub"], b"");
    assert_eq!((o.as_str(), c), ("", 1));
    assert_eq!(e, "tally: sub: Is a directory\n");
}

#[test]
fn invalid_utf8_warns_once() {
    let d = dir("badutf");
    fs::write(d.join("bad.txt"), b"a \xff\n").unwrap();
    let (o, e, c) = run(&d, &["bad.txt"], b"");
    assert_eq!(o, "1 1 4 bad.txt\n");
    assert_eq!(e, "tally: bad.txt: invalid UTF-8, replaced with U+FFFD\n");
    assert_eq!(c, 0);
}

#[test]
fn version_help_and_bad_flag() {
    let d = dir("meta");
    let (o, _, c) = run(&d, &["--version"], b"");
    assert_eq!(o, concat!("tally ", env!("CARGO_PKG_VERSION"), "\n"));
    assert_eq!(c, 0);
    let (o, _, c) = run(&d, &["--help"], b"");
    for s in [
        "FILES",
        "--bytes",
        "--json",
        "--no-total",
        "--sort",
        "lines",
        "words",
        "bytes",
        "name",
        "--version",
    ] {
        assert!(o.contains(s), "help lacks {s}");
    }
    assert_eq!(c, 0);
    assert_eq!(run(&d, &["--no-such-flag"], b"").2, 2);
}

fn sortfix(case: &str) -> PathBuf {
    let d = dir(case);
    fs::write(d.join("b.txt"), "x\n\n\n").unwrap();
    fs::write(d.join("a.txt"), "one two three four\n").unwrap();
    fs::write(d.join("c.txt"), format!("{}\nb\n", "a".repeat(30))).unwrap();
    d
}

fn names(out: &str) -> Vec<&str> {
    out.lines()
        .map(|l| l.split(' ').next_back().unwrap())
        .collect()
}

#[test]
fn sort_keys_order_text_rows() {
    let d = sortfix("sort-text");
    let f = ["b.txt", "a.txt", "c.txt"];
    let go = |k: &str, extra: &[&str]| {
        let mut a = vec!["--sort", k];
        a.extend_from_slice(extra);
        a.extend_from_slice(&f);
        run(&d, &a, b"").0
    };
    assert_eq!(
        names(&go("lines", &[])),
        ["b.txt", "c.txt", "a.txt", "total"]
    );
    assert_eq!(
        names(&go("words", &[])),
        ["a.txt", "c.txt", "b.txt", "total"]
    );
    let bytes = go("bytes", &[]);
    assert_eq!(names(&bytes), ["c.txt", "a.txt", "b.txt", "total"]);
    assert_eq!(bytes.lines().next().unwrap().split_whitespace().count(), 4);
    assert_eq!(
        names(&go("name", &[])),
        ["a.txt", "b.txt", "c.txt", "total"]
    );
    assert_eq!(
        go("bytes", &["--bytes"])
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .count(),
        5
    );
    assert_eq!(
        names(&go("lines", &["--no-total"])),
        ["b.txt", "c.txt", "a.txt"]
    );
}

#[test]
fn sort_bytes_not_chars_and_name_code_point() {
    let d = dir("sort-bytes");
    fs::write(d.join("e.txt"), "ééé\n").unwrap();
    fs::write(d.join("f.txt"), "abcde\n").unwrap();
    let (o, _, _) = run(&d, &["--sort", "bytes", "f.txt", "e.txt"], b"");
    assert_eq!(names(&o), ["e.txt", "f.txt", "total"]);
    for n in ["é.txt", "a.txt", "B.txt"] {
        fs::write(d.join(n), "x\n").unwrap();
    }
    let (o, _, _) = run(&d, &["--sort", "name", "é.txt", "a.txt", "B.txt"], b"");
    assert_eq!(names(&o), ["B.txt", "a.txt", "é.txt", "total"]);
    let (o, _, _) = run(&d, &["--sort", "lines", "é.txt", "a.txt"], b"");
    assert_eq!(names(&o), ["é.txt", "a.txt", "total"]);
}

#[test]
fn sort_json_order_and_failures() {
    let d = sortfix("sort-json");
    let (o, e, c) = run(
        &d,
        &[
            "--json",
            "--sort",
            "lines",
            "missing2.txt",
            "b.txt",
            "missing1.txt",
            "c.txt",
        ],
        b"",
    );
    let v: serde_json::Value = serde_json::from_str(&o).unwrap();
    let got: Vec<&str> = v["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(got, ["b.txt", "c.txt", "missing2.txt", "missing1.txt"]);
    assert!(e.find("missing2").unwrap() < e.find("missing1").unwrap());
    assert_eq!(c, 1);
    let (u, _, _) = run(
        &d,
        &["--json", "missing2.txt", "b.txt", "missing1.txt", "c.txt"],
        b"",
    );
    let u: serde_json::Value = serde_json::from_str(&u).unwrap();
    assert_eq!(u["total"], v["total"]);
    assert_eq!(u["files"][0]["name"], "missing2.txt");
}

#[test]
fn sort_bad_value_is_usage_error() {
    let d = sortfix("sort-bad");
    for a in [
        &["--sort", "chars", "a.txt"][..],
        &["--sort", "LINES", "a.txt"],
        &["--sort"],
    ] {
        let (o, _, c) = run(&d, a, b"");
        assert_eq!((o.as_str(), c), ("", 2));
    }
}

#[test]
fn broken_pipe_exits_quietly() {
    let d = fixtures("pipe");
    let mut child = Command::new(env!("CARGO_BIN_EXE_tally"))
        .current_dir(&d)
        .args(["--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let mut si = child.stdin.take().unwrap();
    let w = thread::spawn(move || {
        for _ in 0..200_000 {
            if si.write_all(b"line of text\n").is_err() {
                break;
            }
        }
    });
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    let status = child.wait().unwrap();
    w.join().unwrap();
    assert_eq!(status.code(), Some(0));
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn stdin_json_invalid_utf8() {
    let d = fixtures("stdinjson");
    let (o, e, c) = run(&d, &["--bytes", "--json"], b"a\xFFb\n");
    assert_eq!(
        o,
        "{\"files\":[{\"name\":\"-\",\"lines\":1,\"words\":2,\"chars\":4,\"bytes\":4}],\"total\":{\"lines\":1,\"words\":2,\"chars\":4,\"bytes\":4}}\n"
    );
    assert_eq!(e, "tally: -: invalid UTF-8, replaced with U+FFFD\n");
    assert_eq!(c, 0);
}

#[test]
fn invalid_stdin_warns_once() {
    let d = fixtures("warnonce");
    let (_, e, c) = run(&d, &[], b"a\xFF\nb\xFF\nc\xFF\n");
    assert_eq!(e.lines().filter(|l| l.contains("invalid UTF-8")).count(), 1);
    assert_eq!(c, 0);
}

#[test]
fn broken_pipe_text_path_mid_output() {
    let d = fixtures("pipemid");
    let mut child = Command::new(env!("CARGO_BIN_EXE_tally"))
        .current_dir(&d)
        .args(vec!["h.txt"; 10_000])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut so = child.stdout.take().unwrap();
    let mut head = [0u8; 256];
    so.read_exact(&mut head).unwrap();
    drop(so);
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0));
    assert_eq!(err, "");
}

#[cfg(unix)]
#[test]
fn non_utf8_file_name_is_counted() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let d = dir("nonutf8name");
    let name = OsStr::from_bytes(b"a\xFFb.txt");
    if let Err(e) = fs::write(d.join(name), "hi\n") {
        eprintln!("skipped: filesystem rejects non-UTF-8 file names ({e})");
        return;
    }
    let out = Command::new(env!("CARGO_BIN_EXE_tally"))
        .current_dir(&d)
        .arg(name)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "1 1 3 a\u{FFFD}b.txt\n"
    );
    assert_eq!(out.stderr, b"");
    assert_eq!(out.status.code(), Some(0));
}

// Invisible and costly: a file name holding a backslash and a colon must be
// printed verbatim; escaping or splitting it would corrupt output silently.
#[cfg(unix)]
#[test]
fn backslash_and_colon_file_name_is_listed_exactly() {
    let d = dir("backslashcolonname");
    fs::write(d.join(r"a\b:c.txt"), "hello world\n").unwrap();
    let (out, err, code) = run(&d, &[r"a\b:c.txt"], b"");
    assert_eq!(out, "1 2 12 a\\b:c.txt\n");
    assert_eq!(err, "");
    assert_eq!(code, 0);
}

// Recurred: a warning written to a closed stderr via `eprintln!` panicked
// (exit 101). The process must report the missing file and exit 1 instead.
#[test]
fn closed_stderr_does_not_panic() {
    let d = dir("closedstderr");
    let mut child = Command::new(env!("CARGO_BIN_EXE_tally"))
        .current_dir(&d)
        .args(["-", "missing-file"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Drop the read end of stderr while the child still waits on stdin.
    drop(child.stderr.take());
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
}

// Invisible and costly: folding or deduplicating operand names would miscount
// with no visible error. Skips on case-insensitive filesystems.
#[test]
fn case_distinct_file_names_are_both_counted() {
    let d = dir("casenames");
    fs::write(d.join("Readme.md"), "hello world\n").unwrap();
    fs::write(d.join("README.md"), "ab cd\nef\n").unwrap();
    let names: Vec<_> = fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    if !(names.iter().any(|n| n == "Readme.md") && names.iter().any(|n| n == "README.md")) {
        eprintln!("skipped: filesystem is case-insensitive (Readme.md and README.md are one file)");
        return;
    }
    let (out, err, code) = run(&d, &["Readme.md", "README.md"], b"");
    assert_eq!(
        out,
        " 1  2 12 Readme.md\n 2  3  9 README.md\n 3  5 21 total\n"
    );
    assert_eq!(err, "");
    assert_eq!(code, 0);
}

// Invisible and costly: a wrong width or dropped row silently corrupts piped output.
#[test]
fn no_total_two_operands() {
    let d = fixtures("nt2");
    let (o, e, c) = run(&d, &["--no-total", "a.txt", "h.txt"], b"");
    assert_eq!(o, " 2  3  9 a.txt\n 1  2 12 h.txt\n");
    assert_eq!(e, "");
    assert_eq!(c, 0);
}

// Invisible and costly: a hidden total must not widen the printed columns.
#[test]
fn no_total_width_from_printed_rows() {
    let d = fixtures("ntw");
    let (o, _, _) = run(&d, &["--no-total", "a.txt", "a.txt"], b"");
    assert_eq!(o, "2 3 9 a.txt\n2 3 9 a.txt\n");
}

// Invisible and costly: single input output must stay unchanged for pipelines.
#[test]
fn no_total_single_and_stdin() {
    let d = fixtures("nts");
    let (o, _, _) = run(&d, &["--no-total", "h.txt"], b"");
    assert_eq!(o, "1 2 12 h.txt\n");
    let (o, _, _) = run(&d, &["--no-total"], b"hello world\n");
    assert_eq!(o, "1 2 12\n");
}

// Invisible and costly: the bytes column must stay aligned without a total.
#[test]
fn no_total_with_bytes() {
    let d = fixtures("ntb");
    let (o, _, _) = run(&d, &["--no-total", "--bytes", "a.txt", "h.txt"], b"");
    assert_eq!(o, " 2  3  9  9 a.txt\n 1  2 12 12 h.txt\n");
}

// Invisible and costly: a changed JSON shape silently breaks consumers.
#[test]
fn no_total_json_unchanged() {
    let d = fixtures("ntj");
    let (a, _, _) = run(&d, &["--json", "--no-total", "a.txt", "h.txt"], b"");
    let (b, _, _) = run(&d, &["--json", "a.txt", "h.txt"], b"");
    assert_eq!(a, b);
    assert!(a.contains("\"total\""));
}

// Invisible and costly: a failed operand must not change rows, width or exit status.
#[test]
fn no_total_missing_file() {
    let d = fixtures("ntm");
    let (o, e, c) = run(&d, &["--no-total", "a.txt", "missing.txt"], b"");
    assert_eq!(o, "2 3 9 a.txt\n");
    assert_eq!(e, "tally: missing.txt: No such file or directory\n");
    assert_eq!(c, 1);
}
