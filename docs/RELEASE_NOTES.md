# Doc4Me release notes

## [Unreleased]

### v1.2.3 highlights and corrections

The following describes the current source checkout and corrects the summary recorded below. The released entry remains unchanged as a historical record.

- Native desktop printing discovers system printers and submits print jobs; the web app uses the browser's print dialog.
- Table formulas support calculations such as `=SUM(ABOVE)` and cell ranges.
- Word 2003 XML can be read, and DOCX handling was improved for references, font sizes, page numbers, document metadata, and Thai text.
- Czech, Croatian, Italian, Portuguese, and Russian spell-checking requires a compatible Hunspell dictionary.
- Thai Distributed alignment spreads full lines between characters while leaving the paragraph's final line naturally spaced. Shift+Enter inserts a line break within the same paragraph or list item; in Thai Distributed alignment, a line ending in this break fills the margin. These are existing capabilities, not new features exclusive to v1.2.3. See the [Thai example and usage](../README.md).

**Current-source limitations:** The released summary below also mentions reusable stamps, Excel `.xls`, MathML, and password-protected Word 97–2003 files. In the current source, the corresponding implementations are not connected to the app, or opening these files is not supported. See the [registered commands](../crates/engine/src/cmd/mod.rs), [supported spreadsheet extensions](../crates/formats/src/sheet.rs), [format modules](../crates/formats/src/lib.rs), and [DOC reader](../crates/docbin/src/lib.rs).

## [d39e8abc] - 2026-12-11

### New in v1.2.3

- Added native desktop printing with printer discovery and print-job submission.
- Added table formulas and reusable document stamps, including save, import, export, rename, and delete actions.
- Expanded legacy document support with password-protected Word 97–2003 files and Word 2003 XML, and added Excel `.xls` and MathML support.
- Improved DOCX handling for references, font sizes, page numbers, document metadata, and Thai text.
- Expanded proofing dictionaries for Czech, Croatian, Italian, Portuguese, and Russian.

## [e4596382] - 2026-12-04

### Fixed in v1.2.2

- Improved cloud API error reporting so service errors are surfaced instead of being obscured as unreadable responses.

## [976a8bc1] - 2026-12-04

### Fixed in v1.2.1

- Fixed OneDrive save conflicts by avoiding stale ETag preconditions when updating files and renaming newly created files when the target name already exists.

## [1.2.0] - 2026-11-29

### New in v1.2.0

- Added an official Thai memo template and three temple accounting templates to File › New.
- Added a configurable font and size for new blank documents, including Design › Set as Default. Existing documents and templates retain their formatting.
- Added Bring to Front, Send to Back, Bring in Front of Text, and Send Behind Text for floating pictures, shapes, and text boxes.
- Redesigned File › Print with page thumbnails, a larger preview, print settings, and a Save a copy as format picker.
- Opened Shape controls while editing a text box and Page Setup by double-clicking a ruler.
- Preserved existing header or footer content when inserting a page number.
- Allowed saves to network shares that do not support chmod or fsync, while still rejecting other save errors.
- Made the pointer picker wide enough to read its items and scroll through them.
- Fixed local recovery load cancellation and the conflicting F11 shortcut.

See [the complete feature changelog](https://github.com/veevie55/doc4me/blob/v1.2.0/changelog.md).
