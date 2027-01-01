//! `doc4me-cli`: Doc4Me from the command line.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod automation_args;
mod opts;
mod report;
mod script;

use std::ffi::OsString;
use std::fmt;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use doc4me_engine::Session;
use opts::{Opts, Spec, Takes};
use report::{escape_output_path, escape_text, json_line_safe, write_validate_report};
use serde_json::{Value, json};

const USAGE: &str = "\
doc4me-cli — Doc4Me from the command line

USAGE:
  doc4me-cli convert <in> <out> [--markup] [--update-fields] [--strict] [--format wordml2003|flatopc]
                    [--flatten-radio-controls]
                                              convert between formats (docx, doc [read], pdf, odt, rtf, html, md, tex, txt, json, xml, png, jpg/jpeg);
                                              --markup (Print Markup): comments beside each page and
                                              tracked changes in pdf/png/jpg, a comment list in html/md/txt;
                                              --update-fields refreshes unlocked fields first;
                                              --strict (pdf/png/jpg) writes nothing and fails if a character
                                              can't be drawn or a picture is missing or unreadable, with the
                                              report on stderr (its last line is JSON);
                                              --format: the kind of .xml file (default flatopc);
                                              --flatten-radio-controls writes locked labels in a Word copy
                                              where editable radio groups can't be kept
  doc4me-cli info <file>                   pages, words, paragraphs, properties (JSON)
  doc4me-cli text <file> [--include-stories]
                                              plain text (--include-stories: headers, footers, their text
                                              boxes and comments too, labelled)
  doc4me-cli inspect <file>                document structure (JSON)
  doc4me-cli render <file> <out.png|out.jpg> [--page N] [--scale S] [--strict]
  doc4me-cli validate <file> [--json]      check a Word file's structure: exit 0 for PASS, 1 for FAIL,
                                              INCOMPLETE or a file that can't be read
  doc4me-cli run [--file F | --template T] [--script JOB.json] [--cmd 'id={json}' …] [--save OUT …] [--print]
                    [--page N] [--scale S] [--flatten-radio-controls] [--author NAME]
                                              run commands headlessly, then save (--author names
                                              who tracked changes and comments are by; --page and
                                              --scale are for a png/jpg save). --script (- is stdin) runs
                                              first: {\"file\"?, \"template\"?, \"commands\": [{\"command\": id,
                                              \"params\"?: {…}} | id, …], \"save\"?: [OUT, …]}, with paths
                                              from the script's folder. Templates: blank, sample, letter,
                                              resume, report, memo
  doc4me-cli commands [--json]             list every command
  doc4me-cli parity [--markdown]           feature-catalog parity
  doc4me-cli mcp [--when-closed open|headless|ask]
  doc4me-cli mcp --connect HOST:PORT
  doc4me-cli mcp [--headless] [--author NAME] [--automation-read-root DIR] [--automation-write-root DIR]
                                              MCP server on stdio (headless, or bridged to the app).
                                              --automation-read-root / --automation-write-root confine
                                              the files the agent's commands read (open, insert text
                                              or picture, mail-merge data, templates…) and write (save,
                                              export, merge output…) to DIR, links followed; a root left
                                              out grants none of its access. They apply to the headless
                                              server and are an error with --connect.
  doc4me-cli zotero <command> <file> [--cmd 'id={json}' …] [--save OUT] [--trace] [--port P]
                                              run a Zotero command on a document (Zotero must be
                                              running): addEditCitation, addEditBibliography,
                                              addNote, refresh, removeCodes, setDocPrefs
                                              (--cmd runs first, e.g. --cmd caret.docEnd)
  doc4me-cli --version

A password-protected file (convert, info, text, inspect, render, run): --password-file PATH, --password PASS
(other programs on the machine can read it) or the variable DOC4ME_PASSWORD, in that order after --password.

Exit status: 0 done, 1 failed, 2 a mistake in the command line (nothing was opened or written).
";

fn open(path: &Path, password: Option<&str>) -> Result<Session, String> {
    let region = system_region();
    let (doc, encrypted) = doc4me_engine::io::open_path_in(path, password, &region).map_err(|e| {
        if doc4me_engine::io::needs_password(&e) { format!("{e} (give it with --password-file, --password or DOC4ME_PASSWORD)") } else { e }
    })?;
    let mut s = Session::new(doc);
    s.system_region = region;
    s.path = Some(path.into());
    if encrypted {
        s.password = password.map(doc4me_engine::io::Password::new);
    }
    Ok(s)
}

/// The password for a protected file: `--password`, then `--password-file` (a trailing newline is
/// dropped), then `DOC4ME_PASSWORD` unless it is blank. No error shows it.
fn password_from(o: &Opts, env: impl FnOnce() -> Option<OsString>) -> Result<Option<String>, Failure> {
    if let Some(p) = o.value("--password")? {
        return Ok(Some(p.to_string()));
    }
    if let Some(path) = o.os_value("--password-file") {
        let raw = std::fs::read_to_string(path).map_err(|e| format!("--password-file {}: {e}", Path::new(path).display()))?;
        return Ok(Some(raw.trim_end_matches(['\r', '\n']).to_string()));
    }
    match env().filter(|p| !p.is_empty()) {
        Some(p) => Ok(Some(p.into_string().map_err(|_| "DOC4ME_PASSWORD is not valid Unicode")?)),
        None => Ok(None),
    }
}

/// Open the file at `i` of the command line, with the password given for it.
fn open_file(o: &Opts, i: usize) -> Result<Session, Failure> {
    let password = password_from(o, || std::env::var_os("DOC4ME_PASSWORD"))?;
    Ok(open(o.file(i), password.as_deref())?)
}

fn system_region() -> doc4me_engine::Region {
    doc4me_engine::Region::from_locale_vars(|name| std::env::var(name).ok(), sys_locale::get_locale)
}

/// The body text for `text`: the plain-text export, so list items keep their bullet or number label.
fn listed_text(doc: &doc4me_doc::Document) -> Result<String, String> {
    let bytes = doc4me_engine::io::save_bytes("out.txt", doc)?;
    let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    // Page and column breaks are control characters in a saved .txt; here they end the line. One at
    // the start of a line follows a line end already.
    let text = text.strip_prefix('\u{000C}').unwrap_or(&text).replace("\n\u{000C}", "\n");
    Ok(text.replace(['\u{000C}', '\u{000E}'], "\n"))
}

/// `--author NAME`: the author recorded on tracked changes and comments (`file.setAuthor`).
fn set_author(s: &mut Session, name: &str) -> Result<(), String> {
    s.run("file.setAuthor", &json!({"name": name})).map(|_| ()).map_err(|e| format!("--author: {e}"))
}

/// The page-image export for an output path: PNG or JPEG by its extension, `None` otherwise
/// (a document format, saved with `file.save`).
fn image_export(path: &str) -> Option<&'static str> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some("file.exportPng")
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("file.exportJpeg")
    } else {
        None
    }
}

/// Take `--automation-read-root` / `--automation-write-root` (each `--flag DIR` or `--flag=DIR`,
/// once) out of `args`, and open the roots, which must be existing folders. Returns the arguments
/// that are left. A malformed root flag is an error, never a root silently left out.
fn automation_roots(
    command: &str,
    args: &[String],
) -> Result<(Option<std::sync::Arc<doc4me_engine::file_access::AutomationRoots>>, Vec<String>), String> {
    let mut found = automation_args::AutomationArgs::new(None, None);
    let mut left = Vec::new();
    let mut it = args.iter().cloned();
    while let Some(arg) = it.next() {
        if !found.consume(&arg, &mut it).map_err(|e| format!("{command}: {e}"))? {
            left.push(arg);
        }
    }
    let roots = doc4me_engine::file_access::AutomationRoots::new(found.read_root.as_deref(), found.write_root.as_deref())
        .map_err(|e| format!("{command}: {e}"))?;
    Ok((roots, left))
}

const PASSWORD: [Spec; 2] = [("--password", Takes::Value), ("--password-file", Takes::Value)];
const FILE_OPTIONS: &[Spec] = &PASSWORD;
const TEXT_OPTIONS: &[Spec] = &[PASSWORD[0], PASSWORD[1], ("--include-stories", Takes::Nothing)];
const CONVERT_OPTIONS: &[Spec] = &[
    PASSWORD[0],
    PASSWORD[1],
    ("--markup", Takes::Nothing),
    ("--update-fields", Takes::Nothing),
    ("--strict", Takes::Nothing),
    ("--flatten-radio-controls", Takes::Nothing),
    ("--format", Takes::Value),
];
const RENDER_OPTIONS: &[Spec] = &[PASSWORD[0], PASSWORD[1], ("--page", Takes::Value), ("--scale", Takes::Value), ("--strict", Takes::Nothing)];
const RUN_OPTIONS: &[Spec] = &[
    PASSWORD[0],
    PASSWORD[1],
    ("--file", Takes::Value),
    ("--template", Takes::Value),
    ("--script", Takes::Value),
    ("--cmd", Takes::Values),
    ("--save", Takes::Values),
    ("--page", Takes::Value),
    ("--scale", Takes::Value),
    ("--print", Takes::Nothing),
    ("--flatten-radio-controls", Takes::Nothing),
    ("--author", Takes::Value),
];
const JSON_OPTIONS: &[Spec] = &[("--json", Takes::Nothing)];
const PARITY_OPTIONS: &[Spec] = &[("--markdown", Takes::Nothing)];
const MCP_OPTIONS: &[Spec] =
    &[("--connect", Takes::Value), ("--author", Takes::Value), ("--headless", Takes::Nothing), ("--when-closed", Takes::Value)];
const ZOTERO_OPTIONS: &[Spec] = &[("--cmd", Takes::Values), ("--save", Takes::Value), ("--trace", Takes::Nothing), ("--port", Takes::Value)];

/// The templates `run` starts from (`file.new`).
const TEMPLATES: &[&str] = &["blank", "sample", "letter", "resume", "report", "memo", "external-letter"];

/// Why a CLI run stopped early.
#[derive(Debug, PartialEq)]
enum Failure {
    /// A real error, reported on stderr with a failing exit status.
    Error(String),
    /// A mistake in the command line, found before anything was opened or written: exit status 2.
    Usage(String),
    /// What a `--strict` export refused: its report, already laid out for stderr.
    Strict(String),
    /// `validate` found something: the report is on stdout, so only the status says it.
    NotPassed,
    /// Whoever read stdout closed it (`doc4me-cli commands --json | head`): there is nobody left
    /// to write to, so stop quietly and exit 0 like other command-line tools.
    StdoutClosed,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Error(e) | Failure::Usage(e) | Failure::Strict(e) => f.write_str(e),
            Failure::NotPassed => f.write_str("the file did not pass"),
            Failure::StdoutClosed => f.write_str("stdout closed"),
        }
    }
}

impl From<String> for Failure {
    fn from(e: String) -> Self {
        Failure::Error(e)
    }
}

impl From<&str> for Failure {
    fn from(e: &str) -> Self {
        Failure::Error(e.into())
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::BrokenPipe { Failure::StdoutClosed } else { Failure::Error(e.to_string()) }
    }
}

/// Write to stdout through one locked handle and flush. Unlike `println!`, a closed stdout comes
/// back as an error (`Failure::StdoutClosed`) instead of a panic.
fn write_stdout(write: impl FnOnce(&mut std::io::StdoutLock<'static>) -> std::io::Result<()>) -> Result<(), Failure> {
    let mut out = std::io::stdout().lock();
    write(&mut out)?;
    out.flush()?;
    Ok(())
}

/// `--page`: from 1.
fn page_option(o: &Opts) -> Result<Option<u64>, Failure> {
    match o.value("--page")? {
        None => Ok(None),
        Some(t) => match t.parse::<u64>() {
            Ok(0) => Err(Failure::Usage(format!("invalid --page `{t}`: page numbers start at 1"))),
            Ok(n) => Ok(Some(n)),
            Err(_) => Err(Failure::Usage(format!("invalid --page `{t}`: not a page number"))),
        },
    }
}

/// `--scale`: device pixels per point.
fn scale_option(o: &Opts) -> Result<Option<f64>, Failure> {
    match o.value("--scale")? {
        None => Ok(None),
        Some(t) => match t.parse::<f64>() {
            Ok(n) if n.is_finite() && n > 0.0 => Ok(Some(n)),
            Ok(_) => Err(Failure::Usage(format!("invalid --scale `{t}`: it must be a finite number above 0"))),
            Err(_) => Err(Failure::Usage(format!("invalid --scale `{t}`: not a number"))),
        },
    }
}

/// Every `--cmd ID` or `--cmd ID={json}`.
fn cmd_options(o: &Opts) -> Result<Vec<(String, Value)>, Failure> {
    o.values("--cmd")?
        .into_iter()
        .map(|spec| {
            let (id, params) = match spec.split_once('=') {
                Some((id, p)) => {
                    let params: Value = serde_json::from_str(p).map_err(|e| Failure::Usage(format!("--cmd {id}: bad JSON params: {e}")))?;
                    (id, params)
                }
                None => (spec, json!({})),
            };
            if id.is_empty() {
                return Err(Failure::Usage("--cmd: no command id".into()));
            }
            if !params.is_object() {
                return Err(Failure::Usage(format!("--cmd {id}: the params must be a JSON object")));
            }
            Ok((id.to_string(), params))
        })
        .collect()
}

/// The extension of `out` as the writer reads it, in lower case.
fn output_extension(out: &str) -> String {
    let file = Path::new(out).file_name().and_then(|name| name.to_str()).unwrap_or("");
    file.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default()
}

/// Is `out` a Word package (.docx, .docm, .dotx, .dotm) by its extension?
fn is_word_output(out: &str) -> bool {
    doc4me_engine::io::is_word_package(&output_extension(out))
}

/// Refuse, before anything is written, an output that can't keep the document's radio groups, in
/// words of the command line rather than the engine's.
fn check_radio_groups(s: &Session, out: &str, flatten: bool) -> Result<(), Failure> {
    if flatten || doc4me_engine::cmd::file::radio_export_warning(&s.doc, out, &json!({"path": out})).is_ok() {
        return Ok(());
    }
    let shown = escape_text(out, false);
    Err(Failure::Error(if is_word_output(out) {
        format!("{shown}: Word files cannot keep editable radio groups. Save to ODT, or add --flatten-radio-controls to write locked radio labels")
    } else {
        format!(
            "{shown}: an .{} file cannot keep editable radio groups. Save to ODT, or to a .docx with --flatten-radio-controls to write locked radio labels",
            output_extension(out)
        )
    }))
}

/// The parameters of `file.save` for a copy at `out`. An output that can't carry the document's
/// password (pdf, html, txt…) is a plain copy.
fn save_params(s: &Session, out: &str, flatten: bool) -> Value {
    let mut v = json!({"path": out});
    if flatten {
        v["copy"] = json!(true);
        v["flattenRadioControls"] = json!(true);
    }
    if s.password.is_some() && !doc4me_engine::io::can_encrypt(out) {
        v["copy"] = json!(true);
    }
    v
}

/// A failed `--strict` export: a refusal carries the report, one `error: …` line for each problem,
/// then its JSON on one line.
fn refusal(s: &mut Session, e: doc4me_engine::CmdError, markup: bool, page: Option<u64>) -> Failure {
    if !matches!(&e, doc4me_engine::CmdError::Failed(m) if m.starts_with("strict export: ")) {
        return Failure::Error(e.to_string());
    }
    let mut params = json!({"markup": markup});
    if let Some(page) = page {
        params["page"] = json!(page);
    }
    Failure::Strict(match s.run("file.strictReport", &params) {
        Ok(report) => {
            let lines = doc4me_engine::strict::lines_from_json(&report);
            let mut text: String = lines.iter().map(|l| format!("error: {}\n", escape_peer(l))).collect();
            text += &json_line_safe(&report.to_string());
            text
        }
        Err(e) => format!("error: strict: refused, and the report could not be made: {}", escape_text(&e.to_string(), false)),
    })
}

/// The confirmation of a save is a result, so it goes to stdout with the others.
fn wrote(path: &str) -> Result<(), Failure> {
    write_stdout(|o| writeln!(o, "wrote {}", escape_output_path(path)))
}

/// What `run` writes to stdout. Once stdout stops taking it, the rest is dropped and the commands
/// and saves still run; a failure other than a reader that hung up is returned at the end.
#[derive(Default)]
struct RunOutput {
    stopped: bool,
    failure: Option<Failure>,
}

impl RunOutput {
    fn take(&mut self, write: impl FnOnce() -> Result<(), Failure>) {
        if self.stopped {
            return;
        }
        if let Err(e) = write() {
            self.stopped = true;
            if e != Failure::StdoutClosed {
                self.failure = Some(e);
            }
        }
    }
}

fn convert(o: &Opts) -> Result<(), Failure> {
    let out = o.text(1)?.to_string();
    let ext = output_extension(&out);
    let image = image_export(&out);
    let (markup, strict, flatten) = (o.has("--markup"), o.has("--strict"), o.has("--flatten-radio-controls"));
    // Before the input is opened: a wrong kind of output is a mistake in the command line.
    if flatten && !is_word_output(&out) {
        return Err(Failure::Usage("convert: --flatten-radio-controls needs a .docx, .docm, .dotx or .dotm output".into()));
    }
    if strict && image.is_none() && ext != "pdf" {
        return Err(Failure::Usage("convert: --strict needs a .pdf, .png or .jpg output".into()));
    }
    let format = o.value("--format")?;
    if let Some(f) = format {
        if ext != "xml" {
            return Err(Failure::Usage("convert: --format needs an .xml output".into()));
        }
        if !matches!(f, "wordml2003" | "flatopc") {
            return Err(Failure::Usage(format!("convert: --format is wordml2003 or flatopc, not `{f}`")));
        }
    }
    let mut s = open_file(o, 0)?;
    if o.has("--update-fields") {
        match s.run("references.updateFields", &json!({"all": true})) {
            Ok(_) => {}
            // A protected document converts as it is.
            Err(e @ doc4me_engine::CmdError::Disabled(_)) => eprintln!("doc4me-cli: warning: {e}"),
            Err(e) => return Err(Failure::Error(e.to_string())),
        }
    }
    let r = match image {
        Some(id) => s.run(id, &json!({"path": out, "page": 1, "markup": markup, "strict": strict})),
        None => {
            check_radio_groups(&s, &out, flatten)?;
            let mut params = save_params(&s, &out, flatten);
            params["markup"] = json!(markup);
            params["strict"] = json!(strict);
            if let Some(f) = format {
                params["format"] = json!(f);
            }
            if ext == "pdf" {
                params["metricFontNotices"] = json!(true);
            }
            s.run("file.save", &params)
        }
    };
    let saved = match r {
        Ok(saved) => saved,
        Err(e) if strict => return Err(refusal(&mut s, e, markup, image.map(|_| 1))),
        Err(e) => return Err(Failure::Error(e.to_string())),
    };
    for pair in saved["metricFontNotices"].as_array().into_iter().flatten() {
        if let (Some(word), Some(used)) = (pair[0].as_str(), pair[1].as_str())
            && doc4me_engine::cmd::font::warns(word, used)
        {
            eprintln!(
                "note: {} is drawn in {}, which measures differently, so lines and pages may not match Word's",
                escape_peer(word),
                escape_peer(used)
            );
        }
    }
    if let Some(warning) = saved["warning"].as_str() {
        eprintln!("doc4me-cli: warning: {}", escape_text(warning, false));
    }
    wrote(&out)
}

fn render(o: &Opts) -> Result<(), Failure> {
    let out = o.text(1)?.to_string();
    let page = page_option(o)?.unwrap_or(1);
    let scale = scale_option(o)?.unwrap_or(2.0);
    let strict = o.has("--strict");
    let mut s = open_file(o, 0)?;
    let mut params = json!({"path": out, "page": page, "scale": scale, "strict": strict});
    if strict {
        // The check and its report must see the page as it is written.
        params["markup"] = json!(false);
    }
    match s.run(image_export(&out).unwrap_or("file.exportPng"), &params) {
        Ok(r) => write_stdout(|o| writeln!(o, "{r}")),
        Err(e) if strict => Err(refusal(&mut s, e, false, Some(page))),
        Err(e) => Err(Failure::Error(e.to_string())),
    }
}

/// `validate`: a reader that hangs up early must not turn a FAIL into a success.
fn validate(o: &Opts) -> Result<(), Failure> {
    let report = doc4me_validate::validate_path(o.file(0)).map_err(|e| escape_text(&format!("{}: {e}", o.file(0).display()), false))?;
    let written = if o.has("--json") {
        let json = serde_json::to_string_pretty(&report).unwrap_or_default();
        write_stdout(|w| writeln!(w, "{json}"))
    } else {
        write_stdout(|w| write_validate_report(w, &report))
    };
    match written {
        Ok(()) | Err(Failure::StdoutClosed) => {}
        Err(e) => return Err(e),
    }
    if report.verdict == doc4me_validate::Verdict::Pass { Ok(()) } else { Err(Failure::NotPassed) }
}

/// The body's text, then every header, footer, their text boxes and the comments, each under a label.
fn text_with_stories(doc: &doc4me_doc::Document, body: &str) -> String {
    use doc4me_doc::{PartKind, StoryRef};
    let mut out = format!("[body]\n{body}");
    let mut add = |kind: &str, id: u32, story: StoryRef| {
        out.push_str(&format!("\n[{kind} {id}]\n{}", doc.shown_final_text(story)));
    };
    for (story, boxes) in doc.header_footer_stories_with_visible_text_boxes() {
        let StoryRef::Part(id) = story else { continue };
        let (kind, box_kind) = match doc.parts.get(&id).map(|part| part.kind) {
            Some(PartKind::Header) => ("header", "header-text-box"),
            Some(PartKind::Footer) => ("footer", "footer-text-box"),
            _ => continue,
        };
        add(kind, id, story);
        for story in boxes {
            if let StoryRef::Part(id) = story {
                add(box_kind, id, story);
            }
        }
    }
    for (&id, comment) in &doc.comments {
        if doc.parts.get(&comment.part).is_some_and(|part| part.kind == PartKind::Comment) {
            add("comment", id, StoryRef::Part(comment.part));
        }
    }
    out
}

fn known_template(name: &str, from: &str) -> Result<(), Failure> {
    if TEMPLATES.contains(&name) { Ok(()) } else { Err(Failure::Usage(format!("{from}: unknown template `{name}` ({})", TEMPLATES.join(", ")))) }
}

/// `run`: the script's commands, then the `--cmd` ones; the script's saves, then the `--save` ones.
fn run_commands(o: &Opts) -> Result<(), Failure> {
    let (page, scale, cmds) = (page_option(o)?, scale_option(o)?, cmd_options(o)?);
    let saves = o.values("--save")?;
    if saves.iter().any(|p| p.is_empty()) {
        return Err(Failure::Usage("run: --save needs a path".into()));
    }
    if o.has("--file") && o.has("--template") {
        return Err(Failure::Usage("run: give --file or --template, not both".into()));
    }
    if let Some(t) = o.value("--template")? {
        known_template(t, "run")?;
    }
    let script = o.os_value("--script").map(|p| script::load(Path::new(p))).transpose()?;
    if let Some(t) = script.as_ref().and_then(|c| c.template.as_deref()) {
        known_template(t, "--script")?;
    }
    // A source named on the command line wins over both of the script's.
    let (mut file, mut template) = (o.os_value("--file").map(OsString::from), o.value("--template")?.map(str::to_string));
    if file.is_none() && template.is_none() {
        file = script.as_ref().and_then(|c| c.file.as_deref().map(OsString::from));
        template = script.as_ref().and_then(|c| c.template.clone());
    }
    let mut s = match (file, template) {
        (Some(f), _) => {
            let password = password_from(o, || std::env::var_os("DOC4ME_PASSWORD"))?;
            open(Path::new(&f), password.as_deref())?
        }
        (None, Some(t)) => {
            let mut s = Session::new_blank_in(system_region());
            s.run("file.new", &json!({"template": t, "replaceBlank": true})).map_err(|e| e.to_string())?;
            s
        }
        (None, None) => Session::new_blank_in(system_region()),
    };
    if let Some(name) = o.value("--author")? {
        set_author(&mut s, name)?;
    }
    let print = o.has("--print");
    let mut stdout = RunOutput::default();
    let step = |s: &mut Session, stdout: &mut RunOutput, id: &str, params: &Value, at: &str| -> Result<(), Failure> {
        let r = s.run(id, params).map_err(|e| escape_text(&format!("{at}{e}"), false))?;
        if print {
            stdout.take(|| write_stdout(|o| writeln!(o, "{id}: {r}")));
        } else if let Some(warning) = r["warning"].as_str() {
            eprintln!("doc4me-cli: warning: {}", escape_text(warning, false));
        }
        Ok(())
    };
    for (n, (id, params)) in script.iter().flat_map(|c| &c.commands).enumerate() {
        step(&mut s, &mut stdout, id, params, &format!("command {} ({id}): ", n.saturating_add(1)))?;
    }
    for (id, params) in &cmds {
        step(&mut s, &mut stdout, id, params, &format!("{id}: "))?;
    }
    let outputs: Vec<&str> = script.iter().flat_map(|c| c.save.iter().map(String::as_str)).chain(saves).collect();
    let flattens = |out: &str| o.has("--flatten-radio-controls") && is_word_output(out);
    if let Some(n) = page.filter(|_| outputs.iter().any(|out| image_export(out).is_some()))
        && !doc4me_engine::cmd::file::has_page_to_export(&mut s, n)
    {
        return Err(Failure::Error(format!("no page {n}")));
    }
    // Every output is checked before the first is written, so a later one of a wrong kind or in a
    // missing folder leaves nothing half done.
    for out in &outputs {
        let shown = escape_text(out, false);
        if let Some(p) = Path::new(out).parent().filter(|p| !p.as_os_str().is_empty() && !p.is_dir()) {
            return Err(Failure::Error(format!("{shown}: folder {} does not exist", escape_text(&p.display().to_string(), false))));
        }
        if Path::new(out).is_dir() {
            return Err(Failure::Error(format!("{shown}: is a folder, not a file")));
        }
        if image_export(out).is_none() {
            check_radio_groups(&s, out, flattens(out))?;
            let options = doc4me_engine::io::ExportOptions { flatten_radio_controls: flattens(out), ..Default::default() };
            doc4me_engine::io::save_bytes_opts(out, &s.doc, &options).map_err(|e| escape_text(&e, false))?;
        }
    }
    for out in outputs {
        let r = match image_export(out) {
            Some(id) => {
                let mut v = json!({"path": out});
                if let Some(n) = page {
                    v["page"] = json!(n);
                }
                if let Some(k) = scale {
                    v["scale"] = json!(k);
                }
                s.run(id, &v)
            }
            None => {
                let v = save_params(&s, out, flattens(out));
                s.run("file.save", &v)
            }
        };
        r.map_err(|e| escape_text(&format!("{out}: {e}"), false))?;
        stdout.take(|| wrote(out));
    }
    stdout.failure.map_or(Ok(()), Err)
}

fn run(args: &[OsString]) -> Result<(), Failure> {
    let cmd = args.first().map(|a| a.to_string_lossy().into_owned()).unwrap_or_default();
    let rest = args.get(1..).unwrap_or_default();
    if rest.iter().any(|a| a == "--help" || a == "-h") {
        return write_stdout(|o| write!(o, "{USAGE}"));
    }
    match cmd.as_str() {
        "convert" => convert(&Opts::parse("convert", rest, &["<in>", "<out>"], CONVERT_OPTIONS)?),
        "info" => {
            let mut s = open_file(&Opts::parse("info", rest, &["<file>"], FILE_OPTIONS)?, 0)?;
            let info = serde_json::to_string_pretty(&s.run("file.info", &json!({})).map_err(|e| e.to_string())?).unwrap_or_default();
            write_stdout(|o| writeln!(o, "{info}"))
        }
        "text" => {
            let o = Opts::parse("text", rest, &["<file>"], TEXT_OPTIONS)?;
            let s = open_file(&o, 0)?;
            let body = listed_text(&s.doc)?;
            let text = if o.has("--include-stories") { text_with_stories(&s.doc, &body) } else { body };
            write_stdout(|o| writeln!(o, "{text}"))
        }
        "inspect" => {
            let mut s = open_file(&Opts::parse("inspect", rest, &["<file>"], FILE_OPTIONS)?, 0)?;
            let tree = serde_json::to_string_pretty(&s.run("document.inspect", &json!({})).map_err(|e| e.to_string())?).unwrap_or_default();
            write_stdout(|o| writeln!(o, "{tree}"))
        }
        "render" => render(&Opts::parse("render", rest, &["<file>", "<out>"], RENDER_OPTIONS)?),
        "validate" => validate(&Opts::parse("validate", rest, &["<file>"], JSON_OPTIONS)?),
        "run" => run_commands(&Opts::parse("run", rest, &[], RUN_OPTIONS)?),
        "commands" => {
            let o = Opts::parse("commands", rest, &[], JSON_OPTIONS)?;
            let s = Session::new(doc4me_doc::Document::new());
            if o.has("--json") {
                let list = serde_json::to_string_pretty(&s.registry.describe()).unwrap_or_default();
                write_stdout(|o| writeln!(o, "{list}"))
            } else {
                write_stdout(|o| {
                    for c in s.registry.all() {
                        writeln!(o, "{:<32} {:<36} {:<24} {}", c.id, c.label, c.shortcut, c.location)?;
                    }
                    Ok(())
                })
            }
        }
        "parity" => {
            let o = Opts::parse("parity", rest, &[], PARITY_OPTIONS)?;
            let s = Session::new(doc4me_doc::Document::new());
            let p = doc4me_engine::catalog::parity(&s.registry);
            if o.has("--markdown") {
                write_stdout(|o| write!(o, "{}", parity_markdown(&p)))
            } else {
                write_stdout(|o| writeln!(o, "{}", serde_json::to_string_pretty(&p).unwrap_or_default()))
            }
        }
        "mcp" => {
            let (roots, rest) = automation_roots("mcp", &text_args(rest.iter().cloned()))?;
            let rest: Vec<OsString> = rest.into_iter().map(OsString::from).collect();
            let o = Opts::parse("mcp", &rest, &[], MCP_OPTIONS)?;
            let author = o.value("--author")?.map(str::to_string);
            let connect = o.value("--connect")?.map(str::to_string);
            let headless = o.has("--headless");
            let when_closed = match o.value("--when-closed")? {
                None => None,
                Some(w) => Some(
                    doc4me_control_key::agents::WhenClosed::from_code(w).ok_or(format!("mcp: --when-closed is open, headless or ask, not `{w}`"))?,
                ),
            };
            // These say to work without the window, whether or not the person lets agents use it.
            let own_session = headless || author.is_some() || roots.is_some();
            if connect.is_some() && headless {
                return Err("mcp: give --connect or --headless, not both".into());
            }
            if when_closed.is_some() && (connect.is_some() || own_session) {
                return Err("mcp: --when-closed goes with the open window only: leave out --connect, --headless, --author and the roots".into());
            }
            if roots.is_some() && connect.is_some() {
                return Err(
                    "mcp: --automation-read-root and --automation-write-root confine the headless server; a running app is not confined by them"
                        .into(),
                );
            }
            let backend: Box<dyn doc4me_mcp::Backend> = match connect {
                // The app's user name is the person's own setting; don't rewrite it from a flag.
                Some(_) if author.is_some() => {
                    return Err("mcp: --author applies to the headless server; with --connect, run file.setAuthor".into());
                }
                Some(addr) => {
                    let remote = doc4me_mcp::Remote::connect(&addr).map_err(|e| format!("can't reach the Doc4Me app at {addr}: {e}"))?;
                    if let Some(w) = remote.key_warning() {
                        eprintln!("doc4me-cli: {w}");
                    }
                    Box::new(remote)
                }
                None if !own_session && let Some(settings) = doc4me_control_key::settings_dir() => {
                    let launch = std::env::current_exe().ok().and_then(|cli| doc4me_mcp::live::launcher(&cli));
                    Box::new(doc4me_mcp::Live::new(doc4me_mcp::LiveConfig {
                        settings,
                        default_folder: doc4me_control_key::agents::default_agent_folder(),
                        when_closed,
                        launch,
                        launch_wait: std::time::Duration::from_secs(40),
                    }))
                }
                None => {
                    let mut headless = doc4me_mcp::Headless::default();
                    // The first document and every new one are on the paper of the system's region.
                    headless.session = Session::new_blank_in(system_region());
                    if let Some(roots) = roots {
                        // Every thread of this process, not only the server's: nothing reaches past the roots.
                        doc4me_engine::file_access::confine_process(roots.clone());
                        let show = |root: Option<&std::path::Path>| root.map_or_else(|| "none".to_string(), |r| r.display().to_string());
                        eprintln!("doc4me-cli: files confined: read root {}, write root {}", show(roots.read_root()), show(roots.write_root()));
                        headless = headless.with_automation_roots(Some(roots));
                    }
                    if let Some(name) = author {
                        set_author(&mut headless.session, &name)?;
                    }
                    Box::new(headless)
                }
            };
            let mut server = doc4me_mcp::Server::new(backend);
            let stdin = std::io::stdin();
            // A client that closes our stdout has hung up: `serve` returns BrokenPipe and we end cleanly.
            Ok(server.serve(stdin.lock(), std::io::stdout())?)
        }
        "zotero" => {
            let o = Opts::parse("zotero", rest, &["<command>", "<file>"], ZOTERO_OPTIONS)?;
            let name = o.text(0)?;
            let command = doc4me_zotero::Command::from_name(name).ok_or_else(|| {
                Failure::Usage(format!(
                    "unknown Zotero command `{name}` (addEditCitation, addEditBibliography, addNote, refresh, removeCodes or setDocPrefs)"
                ))
            })?;
            let cmds = cmd_options(&o)?;
            let mut s = open(o.file(1), None)?;
            for (id, params) in &cmds {
                s.run(id, params).map_err(|e| format!("{id}: {e}"))?;
            }
            let mut opts = doc4me_zotero::client::Options::default();
            if let Some(p) = o.value("--port")? {
                opts.addr.set_port(p.parse().map_err(|_| format!("bad port `{p}`"))?);
            }
            let trace = o.has("--trace");
            let mut bridge = doc4me_zotero::Bridge::new();
            let mut host = doc4me_zotero::Headless::default();
            let out = doc4me_zotero::client::run_command(&opts, command, &mut |call| {
                let r = bridge.handle(&mut s, &mut host, call);
                if trace {
                    eprintln!("← {} {}", escape_peer(&call.method), escape_peer(&clip(&Value::Array(call.args.clone()).to_string())));
                    eprintln!("→ {}", escape_peer(&clip(&String::from_utf8_lossy(&doc4me_zotero::wire::encode_reply(&r)))));
                }
                r
            })
            .map_err(|e| e.to_string())?;
            for a in &host.alerts {
                eprintln!("Zotero: {}", escape_peer(a));
            }
            eprintln!("{} calls, {}", out.calls, if out.completed { "completed" } else { "ended without completing (cancelled?)" });
            if let Some(out) = o.value("--save")? {
                s.run("file.save", &json!({"path": out})).map_err(|e| e.to_string())?;
                wrote(out)?;
            }
            Ok(())
        }
        "--version" | "-V" => write_stdout(|o| writeln!(o, "doc4me-cli {}", doc4me_engine::build_info::describe())),
        "" | "help" | "--help" | "-h" => write_stdout(|o| write!(o, "{USAGE}")),
        other => Err(Failure::Usage(format!("unknown command `{other}`\n\n{USAGE}"))),
    }
}

/// At most 400 characters of `s`, for traces.
fn clip(s: &str) -> String {
    match s.char_indices().nth(400) {
        Some((i, _)) => format!("{}…", s.get(..i).unwrap_or(s)),
        None => s.to_string(),
    }
}

/// Text from another program (Zotero, or whatever answered on its port) for one diagnostic
/// line: backslashes, control characters (newline, escape, C1…), line separators and bidi
/// overrides are shown as escapes (`\\`, `\n`, `\u{1b}`), so it can't end its line, drive the
/// terminal or pass for other output.
fn escape_peer(s: &str) -> String {
    escape_text(s, true)
}

fn parity_markdown(p: &Value) -> String {
    let mut s = String::from(
        "# Doc4Me feature parity\n\nGenerated by `cargo xtask parity` (`doc4me-cli parity --markdown`): the word-processor feature catalog (`crates/engine/src/catalog.rs`) compared with the live command registry.\n\n",
    );
    s += &format!(
        "**{} of {} catalog features have commands ({}%).**\n\n| Tab | Live | Total |\n|---|---|---|\n",
        p["live"], p["total"], p["percent"]
    );
    for t in p["tabs"].as_array().cloned().unwrap_or_default() {
        s += &format!("| {} | {} | {} |\n", t["tab"].as_str().unwrap_or(""), t["live"], t["total"]);
    }
    s += "\n## Missing\n\n";
    for t in p["tabs"].as_array().cloned().unwrap_or_default() {
        let m = t["missing"].as_array().cloned().unwrap_or_default();
        if m.is_empty() {
            continue;
        }
        s += &format!("### {}\n\n", t["tab"].as_str().unwrap_or(""));
        for x in m {
            s += &format!("- {}\n", x.as_str().unwrap_or(""));
        }
        s += "\n";
    }
    s
}

/// The arguments as text. `std::env::args` panics on an argument that isn't valid Unicode (a
/// Latin-1 file name on Linux, WordCraft #1440); such an argument is taken lossily instead, so a
/// file of that name is reported as not found rather than crashing the CLI.
fn text_args(raw: impl IntoIterator<Item = std::ffi::OsString>) -> Vec<String> {
    raw.into_iter().map(|a| a.to_string_lossy().into_owned()).collect()
}

fn main() -> ExitCode {
    // Before anything else: on Linux this may restart the program in place.
    doc4me_engine::malloc_tuning::apply();
    if let Some(problem) = doc4me_engine::cmd::source_date_problem() {
        eprintln!("doc4me-cli: warning: {problem}");
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) | Err(Failure::StdoutClosed) => ExitCode::SUCCESS,
        Err(Failure::Error(e)) => {
            eprintln!("doc4me-cli: {e}");
            ExitCode::FAILURE
        }
        Err(Failure::Usage(e)) => {
            eprintln!("doc4me-cli: {e}");
            ExitCode::from(2)
        }
        Err(Failure::Strict(report)) => {
            eprintln!("{report}");
            ExitCode::FAILURE
        }
        Err(Failure::NotPassed) => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests;
