//! `doc4me-cli validate` through the binary: its report and its exit status.
use std::process::Command;

fn exec(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_doc4me-cli")).args(args).output().unwrap();
    (out.status.code().unwrap(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Every template the app starts from saves as a file the checker passes, with nothing worth an error in it.
#[test]
fn every_template_saves_a_file_that_passes() {
    let dir = std::env::temp_dir().join(format!("doc4me-cli-validate-templates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut failed = Vec::new();
    for template in ["blank", "sample", "letter", "resume", "report", "memo", "external-letter"] {
        let path = dir.join(format!("{template}.docx"));
        let path = path.to_string_lossy();
        assert_eq!(exec(&["run", "--template", template, "--save", &path]).0, 0);
        let (code, out, err) = exec(&["validate", &path]);
        if code != 0 {
            failed.push(format!("{template}: {out}{err}"));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// PASS is 0; FAIL, INCOMPLETE and a file that can't be read are 1; a mistake in the command line is 2.
#[test]
fn validate_exits_0_for_pass_1_for_anything_else_and_2_for_usage() {
    let dir = std::env::temp_dir().join(format!("doc4me-cli-validate-exit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.docx").to_string_lossy().into_owned();
    assert_eq!(exec(&["run", "--template", "sample", "--save", &good]).0, 0);
    let (code, out, _) = exec(&["validate", &good]);
    assert_eq!((code, out.lines().next()), (0, Some("PASS")), "{out}");
    let (code, out, _) = exec(&["validate", "--json", &good]);
    assert_eq!(code, 0);
    assert!(out.contains("\"verdict\""), "{out}");
    let broken = dir.join("broken.docx");
    std::fs::write(&broken, b"not a zip").unwrap();
    let (code, out, _) = exec(&["validate", &broken.to_string_lossy()]);
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("FAIL") || out.starts_with("INCOMPLETE"), "{out}");
    let (code, _, err) = exec(&["validate", "/definitely/not/there.docx"]);
    assert_eq!(code, 1);
    assert!(err.starts_with("doc4me-cli: /definitely/not/there.docx:"), "{err}");
    for bad in [&["validate"][..], &["validate", &good, &good], &["validate", &good, "--bogus"]] {
        assert_eq!(exec(bad).0, 2);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Tracked text, a comment, a table, an equation, a chart, drawings, a header and footer, a watermark,
/// a caption, a table of contents and a footnote together: what they write fits together.
#[test]
fn a_document_with_one_of_everything_passes() {
    let dir = std::env::temp_dir().join(format!("doc4me-cli-validate-everything-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("job.json");
    std::fs::write(
        &script,
        r#"{"template":"blank","commands":[
{"command":"text.insert","params":{"text":"Alpha beta gamma"}},
{"command":"review.trackChanges","params":{"value":true}},
{"command":"text.insert","params":{"text":" tracked"}},
{"command":"review.newComment","params":{"text":"note"}},
{"command":"insert.table","params":{"rows":3,"cols":3}},
{"command":"insert.equation","params":{"text":"a/b"}},
{"command":"insert.chart"},{"command":"insert.shape","params":{"kind":"star"}},{"command":"insert.textBox"},
{"command":"insert.smartArt"},{"command":"insert.wordArt","params":{"text":"Art"}},
{"command":"insert.header","params":{"text":"H"}},{"command":"insert.footer","params":{"text":"F"}},
{"command":"insert.closeHeader"},{"command":"design.watermark","params":{"text":"DRAFT"}},{"command":"review.trackChanges","params":{"value":false}},{"command":"references.caption"},{"command":"references.toc"},{"command":"references.footnote","params":{"text":"fn"}}
],"save":["big.docx"]}"#,
    )
    .unwrap();
    let (code, _, err) = exec(&["run", "--script", &script.to_string_lossy()]);
    assert_eq!(code, 0, "{err}");
    let (code, out, _) = exec(&["validate", &dir.join("big.docx").to_string_lossy()]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("WARNING"), "{out}");
}
