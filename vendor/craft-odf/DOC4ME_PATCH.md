# Doc4Me patch to craft-odf 0.1.0

Origin: `crates/odf` of https://github.com/storytold/craft-libs at commit `c09cc994ba803972cbf7ae7f0c911035a6f43ce4`, MIT OR Apache-2.0 (both licences are kept here).

Local changes:

- `src/text/body.rs`, `src/text/body/drawing.rs`, `src/text/writer/drawing.rs`: the title and description (alternative text) of text boxes and shapes are read and written. Upstream keeps them for pictures only.
- `src/text/forms.rs`, `src/text/body.rs`, `src/text/writer.rs`: the label of a check box or radio button is shown beside it and saved back into the control (`form:label`, told apart from `form:title`), and `form:disabled` is kept as a locked control.
- `src/text/refile.rs`: `refile_kept` files kept markup by what paragraphs are after a trip through another document model. Upstream needs none, as its readers' model is the application's.
- `src/text/kept.rs`: a control's label, title, lock and value that were changed or taken away are not put back from the file.
- `Cargo.toml`: the workspace's versions are written out, development dependencies left out.
- The crate's own tests and test modules are left out. Doc4Me's tests of these readers and writers are in `crates/formats/src/odt_tests.rs`, `odt_flat_tests.rs` and `crates/engine`.

The workspace selects this copy with `[patch."https://github.com/storytold/craft-libs"]`. Drop it once upstream has the changes.
