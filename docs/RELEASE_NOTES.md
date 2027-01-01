# Doc4Me release notes

## [Unreleased]

- New from KhianKrub: Insert › QR Code makes a QR code from a link or text, with your own size, colour and logo, and saves it as PNG or SVG.
- Watermarks can be a picture, and a text watermark can have its own font and size. Design › Secrecy and Urgency stamps the Thai official classes on every page.
- A multilevel list's level can have its own number style, such as ก. or 1.1.1, and a whole list can use Thai digits.
- Find and Replace can leave words you name untouched, suggest those words from the document, and match whole Thai words by dictionary. Both are off until you choose them.
- File › New has a Thai external letter (หนังสือภายนอก).
- Layout › Orientation › Rotate This Page turns only the page you are on. Choose it again to turn the page back.
- With two or more objects selected, the Align menu can line them up with each other and space them evenly. Right-click an object to delete all selected objects, add text to a shape, or compress a picture.
- View › Book Pages shows the cover alone and then facing pages. Each ruler can be shown on its own: right-click the Ruler box.
- Right-click a table of contents or a table of figures to update only its page numbers and keep what you typed. Right-click a caption to renumber the captions or remove it.
- A long table can repeat its caption at the top of each further page, as "Table 1 (continued)" or "ตารางที่ 1 (ต่อ)". Right-click the table and choose Repeat Caption on Next Page. It is off until you choose it.
- AutoCorrect Options has a new choice for Thai: a vowel or tone mark typed over another replaces it. It is off by default.
- Insert › Shapes has the other standard shapes of the .docx format, by category. A file that uses one shows it as drawn, not as a box.
- Table cells can have diagonal borders. Lists can be numbered with Thai letters, Thai digits or Thai words.
- SmartArt has 11 more layouts, including an organization chart, a timeline, a funnel and gears.
- Charts and diagrams can be dragged and resized on the page.
- The Selection pane can rename, hide, lock, reorder, ungroup and delete objects.
- The font list can keep fonts you pin at the top and show only fonts from SIPA, TLWG or Google.
- Header and footer tools can insert an alignment tab: left, center or right.
- A recipient list with Thai headings is matched by itself, and its greeting line is in Thai.
- Paste into Every Selected Cell fills all the selected table cells. Right-click two or more selected cells to find it.
- Converting to Thai or Arabic digits can cover the whole document, through the command's `scope`.
- A picture's transparency can be any percentage, in the picture pane.
- File › Options › General has Open each file in one window only. It is off by default.
- In a narrow window, comments can show as small markers at the page's edge. Click one to open its comment. Turn this on in File › Options › Display.
- Table Properties has Keep with next, and the `table.properties` command sets every column's width, the cell margins and the background in one step.
- Older Russian and Turkish spelling dictionaries (KOI8-R, Windows-1251 and ISO 8859-9) can be installed.
- File › Options has a search box. Type a setting's name, then click a result to go to it.
- Moving a picture or shape with the arrow keys shows its distance from the paper's edges for a moment, as dragging does.
- Right-click selected text that has Thai digits to convert them to Arabic digits.
- A recipient list in CSV that would fill the computer's memory is refused while it is read.
- Fixed: on Windows and Linux, Ctrl+Q reset the paragraph's formatting and also closed the window. It now only resets the formatting.
- Fixed: turning off Check spelling as you type is now remembered the next time Doc4Me starts.
- Fixed: turning table gridlines on or off no longer scrolls the page back to the cursor.
- Fixed: a text watermark in a Thai font, such as ร่าง or ลับ, is now in the middle of the page. It used to sit up and to the left, partly off the paper.
- Fixed: a very long run of text without a decimal point after a decimal tab no longer slows the page down.
- Fixed: when several paragraphs were pasted from another document, the first could join an unrelated list there. It now keeps its own list and style.
- Fixed: a pasted copy of commented text shared its comment with the original, so deleting one comment deleted both. The copy now gets its own comment.
- A table row now splits across pages when one cell's text starts below the page's end, instead of moving over whole.
- A STYLEREF field that finds no text now says "Error: no paragraph in this style."
- Text pasted from a dark web page or program no longer comes out white on a white page. Doc4Me changes colours that can't be read where they land, and keeps colours that can.
- A new [porting report](https://github.com/veevie55/doc4me/blob/main/docs/porting-report.md) (in Thai) sums up which WordCraft features are in Doc4Me, how they were checked and what is left. The command comparison with WordCraft was run again on the current code, with the same result.
- Links to the source code in the WordCraft parity audit open again.

## [1.2.6-rc.4] - 2026-12-30

This is a pre-release for testing. It covers the changes since the 1.2.5 source of 18 December (`209ac95d`). The full list is in [CHANGELOG.md](https://github.com/veevie55/doc4me/blob/main/CHANGELOG.md).

### Before you install

- Some documents may break lines or pages in different places, because the page layout is now closer to Word.
- Earlier Doc4Me builds can't read recovery files or JSON documents saved by this version.
- Building from source needs Rust 1.95 or newer.

### New in v1.2.6-rc.4

**Documents and windows**

- Open several documents at once, put two side by side, or open one document in a second window. Each document has its own recovery copy.
- New documents can start from your own Normal template and from templates you save.
- Edit Markdown files as text with View › Markdown.

**Writing and formatting**

- Pointing at a style, font, size, colour, theme or table style shows the result on the page before you click.
- Table styles have all thirteen parts, and you can make and change your own.
- Several pictures or shapes can be sized, rotated, filled and outlined together. Objects inside a drawing canvas can be edited one by one.
- More shapes, line ends, dash styles, gradients, page background pictures, and radar and bubble charts.
- Dialogs for Hyperlink, Page Number Format, Bookmark, Table Formula, Sort, Drop Cap, Cross-reference, and Date and Time.
- The Navigation pane shows headings as a tree that you can fold, promote, demote and search.

**Review and forms**

- Track Changes covers table rows, columns, cells, merges, style changes, headers, footers, notes and text boxes. Each change can be accepted or rejected on its own.
- In a form protected for filling in, you can format the text inside its fields. Locked fields stay locked, and buttons the form doesn't allow are greyed out.
- Spelling follows the region of the text, such as US or British English. Grammar checks for French, Spanish, Indonesian, Gujarati and Hindi work offline.

**Thai and other languages**

- Insert › Text › Stamp adds Thai office stamps with your unit's name, place and ink colour.
- Compare works word by word in Thai, Lao and Khmer.
- Arabic, Hebrew, Persian, Urdu and Pashto show the window from right to left. Arabic, Hebrew and Indic letters join and order correctly in the interface.
- Many more messages, menus and dialogs are translated. Most translations are AI drafts that native speakers haven't reviewed.

**Printing**

- Print several pages per sheet or a booklet, with a preview of each sheet as it prints.
- Printer Properties shows what the printer's driver offers, such as paper trays and quality.

**Keyboard and accessibility**

- KeyTips reach every ribbon tab, button and dialog launcher, and the File page.
- Screen readers hear names for buttons, lists, links and document objects.
- Check Accessibility finds low contrast, unclear links and headings made without a style.

**Agents and command line**

- AI agents can work in your open window when you allow it in File › Options › Agents. It is off until you turn it on, and limited to the folders you choose.
- `doc4me-cli validate FILE` checks the structure of a Word file. The CLI also runs JSON scripts and opens password-protected files.

### Fixed in v1.2.6-rc.4

- Watermarks, shape gradients, dashes and paragraph spacing given in lines are kept when you save a Word file.
- OpenDocument and RTF files keep comments, notes, tracked changes, fields, text boxes and right-to-left text.
- Files from Word 6.0 and Word 95 open. Thai text in older RTF and text files opens correctly.
- Dates, times and document properties inserted in a header, footer or text box are saved with their value.
- Mail merge finds the separator of a CSV list whose column names span several lines, and skips blank lines at the top of the file.
- Commands on a selected table column change only the cells you selected.
- While a dialog is open, typing and shortcuts no longer reach the document behind it. Enter on Cancel cancels.
- If a command fails, Doc4Me stays open, puts the document back as it was and shows the reason in your language.
- In the CLI and MCP server without a window, commands that arrange windows report an error instead of success.

### Known limits

- Doc4Me is still alpha software. Keep a copy of important documents.
- Not yet tested on real devices: printers, screen readers, input methods, Wayland and network folders.
- The packages in this release are for Windows x86, Windows x64 and Linux. They are not signed, so Windows may show a warning.

## [209ac95d] - 2026-12-18

### New & Fixed in v1.2.5

- Google Drive file opening now requests read-only access on desktop and web. Saving keeps its existing write permission flow.
- Bundled TH SarabunPSK and TH Sarabun New across desktop and web builds, with their license notices included in the packages.
- Completed all 90 language catalogs with 3,319 source keys. `en-gb` uses British English; untranslated entries in other catalogs use English fallback text.
- Added a Ribbon display menu with full 3-row, compact 2-row, and tabs-only 1-row layouts. The choice persists on desktop and web, and the full layout restores the original Ribbon.
- Improved document recovery and section preservation when reading DOCX, ODT, and RTF, and fixed page-break deletion and print settings behavior.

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
