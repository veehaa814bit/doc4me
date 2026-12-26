# Doc4Me patch to craft-rtf 0.1.0

Origin: `crates/rtf` of https://github.com/storytold/craft-libs at commit `c09cc994ba803972cbf7ae7f0c911035a6f43ce4`, MIT OR Apache-2.0 (both licences are kept here).

Local changes (`src/doc/word.rs`, `src/doc/reader.rs`, `src/doc/state.rs`, `src/doc/export.rs`):

- The gutter margin is read and written (`\gutter`, `\guttersxn`).
- The size that kerning starts at is read and written (`\kerning`).
- `\pard` keeps the font's character set and `\plain` returns to the default font's. Upstream loses it, which garbles Thai written as `\'xx` bytes after either.
- `Cargo.toml`: the workspace's versions are written out, development dependencies left out.
- The crate's own tests and test modules are left out. Doc4Me's tests of this reader and writer are in `crates/formats/src/rtf_tests.rs` and `tests.rs`.

The workspace selects this copy with `[patch."https://github.com/storytold/craft-libs"]`. Drop it once upstream has the changes.
