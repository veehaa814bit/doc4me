# Doc4Me release notes

## [Unreleased]

- The Ribbon highlighter can color successive text selections and exits with Escape. Highlight commands reuse the last chosen color. HTML imports preserve highlights and background shading separately.
- Added columns for selected text and relative page navigation. Text-to-table conversion supports paragraph and custom character separators, column count, and AutoFit. You can also convert selected table rows back to text and merge cells before splitting them into rows or columns.
- Strict PDF reports count omitted images beyond the display limit, distinguish unsupported picture formats, and flag image and glyph truncation separately.
- Fit One Page restores font and spacing limits independently when the original formatting is restored, including after reopening the DOCX.
- Drawing Canvas can list all members while one is selected. Listing leaves the document and undo history intact.
- Added commands for the caret context menu, resetting interface size, showing or hiding the Quick Access Toolbar, and navigating Print Preview.
- Recovery can reclaim older backup generations after confirmation. Connected command discovery lists Interface Theme, Text Highlighter, and Reclaim Recovery Backups.
- Quick Parts and AutoText can be saved in the current DOCX. Document Quick Parts appear in the Quick Parts menu.
- Language Packs show download progress, per-language errors, and source information. Refresh checks the pinned catalog through Online Services.
- Code changes are recorded in both the changelog and these release notes.

## [1.2.5 · 209ac95d] - 2026-12-18

### New & Fixed in v1.2.5

- Google Drive file opening now requests read-only access on desktop and web. Saving keeps its existing write permission flow.
- Bundled TH SarabunPSK and TH Sarabun New across desktop and web builds, with their license notices included in the packages.
- Completed all 90 language catalogs with 3,319 source keys. `en-gb` uses British English; untranslated entries in other catalogs use English fallback text.
- Added a Ribbon display menu with full 3-row, compact 2-row, and tabs-only 1-row layouts. The choice persists on desktop and web, and the full layout restores the original Ribbon.
- Improved document recovery and section preservation when reading DOCX, ODT, and RTF, and fixed page-break deletion and print settings behavior.
- Improved the UI translations and document editing workflow while preserving existing document data and file compatibility.

## [586954b2] - 2026-12-15

### New in v1.2.4

### v1.2.4 highlights

The following describes the current source checkout and corrects the summary recorded below. The released entry remains unchanged as a historical record.

- Native desktop printing discovers system printers and submits print jobs; the web app uses the browser's print dialog.
- Table formulas support calculations such as `=SUM(ABOVE)` and cell ranges.
- Czech, Croatian, Italian, Portuguese, and Russian spell-checking requires a compatible Hunspell dictionary.
- Thai Distributed alignment spreads full lines between characters while leaving the paragraph's final line naturally spaced. Shift+Enter inserts a line break within the same paragraph or list item; in Thai Distributed alignment, a line ending in this break fills the margin. These are existing capabilities, not new features exclusive to v1.2.4. See the [Thai example and usage](../README.md).

## [d39e8abc] - 2026-12-11

### New in v1.2.3

- Added native desktop printing with printer discovery and print-job submission.
- Added table formulas and reusable document stamps, including save, import, export, rename, and delete actions.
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
