# Doc4Me release notes

## [Unreleased]

- Press Alt or F10 for KeyTips on every ribbon button, box and dialog launcher, on the contextual and Developer tabs too, in every interface language. Buttons with a menu open it.
- Insert and Edit Hyperlink have a dialog with text, address, tip and places in the document. Right-click a link to edit, open, copy or remove it.
- Position places a picture or shape in line, at one of nine places on the page, or opens the layout options.
- Command search opens the dialog, menu, pane or File page where a command needs more from you.
- Modify Style can change the style for new documents too.
- Opening a template from the file manager starts a new document from it; File › Open still opens the template.
- Doc4Me starts on the Home tab. Clicking into a text box shows Shape Format.
- Choosing a ribbon menu item with Enter no longer deletes the selected text, and Ctrl+H always opens Find and Replace.
- Typing goes on in the document after you click a tab, a check box, empty ribbon space or the status bar.
- The File pages say why a document couldn't be opened or saved.
- The arrow keys and the mouse wheel step the Font and Font Size boxes.
- The title bar and status bar fit narrow windows, and the interface fits small screens with a very large system scale.
- Page Setup has paper size, header and footer distance, vertical alignment, different first page and Apply to. When the margins don't fit the paper it says so and stays open.
- Paragraph has first line and hanging indents, every kind of line spacing, outline level and a preview.
- Font and Paragraph over text that differs leave those boxes blank, and OK changes only what you set.
- File › Info › Advanced Properties… adds, changes and deletes the document's custom properties.
- While a dialog is open, typing, shortcuts and clicks no longer reach the document behind it. Find, Replace, Go To, Symbol, Cross-reference and the like still work beside the document.
- Number boxes no longer change a document's value just by showing it.
- Modify Style and the mail merge records dialog say what is wrong and stay open instead of dropping or changing what you typed.
- Space before or after a paragraph set in points replaces automatic spacing.
- More of the interface is translated: 9,060 entries in 55 languages. Thai is complete apart from names such as products, paper sizes and keys.
- Align on Layout, Shape Format and Picture Format has all six positions: left, center, right, top, middle and bottom, against the page or the margins.
- Links on pictures, shapes and text boxes work: point to see the address, Ctrl+click to follow it.
- Pictures and shapes behind the text can be dragged through it. Ctrl+Shift+drag copies along a straight line.
- Size boxes for pictures, shapes and charts use your measurement unit and accept sizes such as 3 cm or 300 px. Tabbing through a number box no longer rounds its value, and Esc drops what you typed.
- Shortcuts such as Ctrl+S and Ctrl+B work while you are in a box on the ribbon; Save, Find and view shortcuts also work from a pane's box.
- Typing goes on in the document after you close a menu, pick a color or tick a check box.
- Esc in a text box selects the box, so Delete removes it.
- Comments, replies and alt text you are still typing are saved with the document.
- Double-click switches straight between the header and the footer, and selects a word in a footnote. A click with the Format Painter formats the word.
- Right-click shows a formatting bar beside the menu, and Update Field on a table of contents.
- Picture Format shows when a picture is among the selected objects, whichever you picked first. Numbering has a. b. c.
- The first save suggests the document's first words as its name. Export saves a copy and says why when it can't.
- Boxes in dialogs, panes and Options have names for screen readers.
- Deleting with an input method keeps the controls and objects beside the text.
- The Navigation pane stays open or closed as you left it.
- Table styles have all their thirteen parts (header and total rows, first and last columns, bands and corners), each with its own font, colours, borders and alignment. New Table Style and Modify Table Style edit them with a live sample.
- Shapes, pictures and text boxes inside a drawing canvas are picked, moved, resized, turned and cropped on their own with the mouse, and Shape Format works on the one picked.
- Shape Format shows while you type in a text box, and formats that box.
- The page stays where you are reading when you save, export, print, select everything, undo a pen stroke or drag a table or a shape.
- Selecting table rows, columns or cells with the mouse keeps them selected when you let go.
- Typing right after a click in a text box goes into the box, and a double-click there selects the word.
- The move and resize handles of a table show while the caret is in it. Shift+click beside a row extends the selection into the table; triple-click selects the document.
- Floating lines have a handle at each end. Hold Alt while dragging to place an object freely.
- Text with footnotes or endnotes can be copied and pasted. Keep Text Only with nothing on the clipboard no longer deletes the selected text.
- Pictures you paste shrink to the cell, text box or column they go in.
- Captions with labels of your own are found by cross-references and tables of figures.
- Styles built on a list style follow it when its list changes, and style sets keep the styles you made.
- New installations measure in your region's unit, such as centimetres in Thailand. Your existing setting stays.
- Releases continue to publish their build files, source commit and checksums when release notes are missing; the workflow skips the notes and publishes without note text.
- Thai text in Word files that use the theme's fonts is drawn in the theme's Thai font, such as Cordia New, and stays tied to the theme when you save. Changing the theme fonts changes that text too.
- Drag the first line, hanging, left and right indent markers on the ruler, each on its own; Esc takes the drag back. The ruler shows the page you are looking at.
- OpenDocument (`.odt`) files keep the space around their tables and paragraphs, and their tab stops, as the file sets them.
- Turned pictures in a line take the room Word gives them.
- Table cells that set only some of their margins take the others from the table.
- Files that name no font open in Times New Roman, as in Word. New documents still use Sarabun.
- A page background picture set in the middle of the page is no longer stretched in PDFs.
- WordArt-style text in a text box inside a group is drawn with its effect.
- Cross-references are links: Ctrl+click goes to the heading, figure or bookmark they refer to, and PDFs keep the link.
- Text frames keep their footnotes, logos and place on the page, and text that has no room beside a frame goes on to the next page.
- Pictures in a line move up and down with the position set for their text, and raised or lowered text no longer makes lines taller than Word does.
- Dot leaders are spaced as in Word and line up from one line of a table of contents to the next.
- Read Mode shows its Sepia and Inverse page colours.
- Text you compose with an input method (Japanese, Chinese, Korean and others) is drawn in the document's own font and size, on the line.
- Clicking the text of a text box inside a group lets you type there.
- Table rows with borders of their own show them.
- A drawing you change to floating goes in front of the ones already there.
- Footnotes that run on to another page stay above the bottom margin when the section is centred vertically.
- WMF and EMF pictures show Thai and other text their font has no letters for.
- A picture too large to open says so instead of showing an empty box.
- The caret can be seen on dark highlighting.
- Pages with large pictures scroll more smoothly.
- The Bullets, Numbering and Multilevel List menus show a picture of each list level under Change List Level; click one, or type its number, to move the paragraph there.
- An equation with a power on a power, such as `〖a^b〗^c`, keeps its form when you edit it, without gaining brackets.
- `doc4me-cli validate` reads file names in packages the way current zip tools do, and says when a name can't be known.
- In equations, a number with several digits or a decimal point is one item: `12.5^2` squares all of it.
- A line two paragraphs share gets one line number.
- The Paste icon on Home pastes at once; the label and arrow below it open the menu.
- Date and Time, Cross-reference, Chart Title and Cell Margins have dialogs, and a date format of your own can be the default.
- The Bullets menu has a library that remembers the bullets you define, and lists can be numbered 1.01 or 1(a)(1).
- Check boxes in the text are reached with the arrow keys and ticked with Space, and are deleted or cut whole.
- Paste on the ribbon goes into the comment or search box you are typing in instead of the document.
- Reply, Resolve and Delete in the selected comment balloon work with the mouse.
- Right-clicking a word inside a selection offers spelling suggestions and synonyms for that word.
- Selecting across a table shades whole cells, empty ones too.
- Arrow keys move between table cells the way the table looks, also in right-to-left tables and merged cells.
- Tables of contents leave out headings that are marked as deleted and get page numbers right after page breaks.
- Clear All Formatting keeps the paragraph's formatting when only part of its text is selected.
- Table columns, comment shading, paragraph shading and underlined pictures are laid out closer to Word.
- Captions and new tables of contents can't be inserted while Track Changes is on, because they could not be rejected; updating a table of contents still works.
- Options has a default zoom for documents.
- The web version loads the fonts installed on your computer (Chromium browsers, with your permission) and copies and pastes formatted text.
- If the window can't start, Doc4Me says why instead of closing silently.
- Buttons, menus and boxes have names in your language for screen readers.
- `doc4me-cli validate` also checks the dates and encoding of the document properties.
- `doc4me-cli validate FILE` checks the structure of a Word file and lists what is wrong with it.
- `doc4me-cli` opens password-protected files, runs jobs from a JSON script, saves to several files at once and can refuse an export that would leave out characters or pictures. A mistyped command now exits with status 2, and "wrote …" goes to standard output.
- Bookmark, Macros, table Formula and table Sort have dialogs.
- Shape Fill has a Gradient menu, and the Format Shape pane edits the gradient's stops, direction and angle.
- Underline colours, Accept or Reject All with Stop Tracking, and Delete All Comments are on the ribbon menus.
- Search Commands suggests commands, works with the arrow keys and can search the document instead.
- CMYK JPEG pictures keep their colours in PDFs whichever viewer opens them.
- A comment edit or reply that can't be saved keeps your text and says why.
- F7 opens a Spelling & Grammar pane with suggestions, Ignore, Add to Dictionary and Add to AutoCorrect.
- Font lists start with your recently used fonts.
- Backspace and autocorrect of Android keyboards work in the web version.
- Hold Ctrl+Shift while dragging an object to copy it straight along one axis.
- Symbol menus name each character in its tooltip.
- In a comment, Ctrl+Enter saves and Esc puts the text back; a resolved comment is read-only until you reopen it.
- The Print page always shows the Pages box.
- `.odt` files keep everything you did not edit: unknown markup, styles and sections are written back as they were.
- Charts in `.odt` files show and can be edited, and charts are saved to `.odt` as charts instead of pictures.
- The three-column header and footer is a borderless table, so each part can be typed in on its own.
- A value picked in a content control takes the control's formatting instead of the grey placeholder look.
- The Mail Merge Recipients box no longer drops filtered-out recipients on OK; it also gains a Find box and "Show only records that will be merged".
- Page Setup menus mark the current margins, orientation, size and columns.
- The Style Inspector names every property in words, and the status bar follows the page in view and says when a footnote or endnote is being edited.
- Focus mode has an Exit button.
- Find and Replace commands refuse misspelled or wrongly typed options instead of ignoring them.
- "Remove my name when saving" now also applies to `.odt` files.
- Strict PDF and page-image export also checks the page background picture and explains problems in plain words.
- Fallback fonts are loaded only when they have the needed character, which saves memory with large CJK fonts installed.
- Chinese and Japanese text gets Word's small space beside Latin letters and digits, so lines break closer to where Word breaks them.
- Long equations wrap inside brackets, equation rows without an alignment mark are centered, and symbols the math font lacks no longer show as boxes.
- You can type Thai, Arabic and full-width digits in size and measurement boxes.
- A check box keeps the same look when you tick it, even when its font is missing.
- Dates and times in `.ods` mail-merge lists are read correctly, including time zones and fractions of a second.
- Malformed web links are no longer handed to the system, which could have opened a local file.
- You can let AI agents work in your open window from File › Options › Agents. They only open and save files in the folders you choose, and you can turn them off at any time. It is off until you turn it on.
- Files from Word 6.0 and Word 95 open, and tracked formatting changes in .doc files stay tracked, so you can still accept or reject them.
- Cutting or deleting a whole table with Track Changes on marks its rows as deleted too, so accepting the change removes the table instead of leaving an empty one.
- Scripts and AI agents that drive the app can press buttons by name, fill in and answer dialogs, work on a document in the background, and insert a filled table in one step. See docs/control-protocol.md and docs/mcp.md.
- Pointing at a style, font, size, colour, line spacing, theme or table style on the ribbon shows the result on the page before you click.
- When a document is open in two windows, the caret in one keeps its place in the text while you edit in the other.
- Spelling dictionaries already on your computer, such as LibreOffice's, are used for languages you haven't downloaded.
- Text pasted in a bold or italic face such as Arial-BoldMT uses the main font with Bold or Italic on, so you can turn them off.
- Tracked changes that took a paragraph out of a list are kept in Word files.
- Repeated Spanish words are found even when their accents were typed on different systems.
- In text set in columns, the ruler shows the space between them. Drag its edges to change the columns' width and spacing.
- Point at a tracked change to see what it is, who made it and when.
- An equation you are editing has a frame, with the part you are in shaded and a button that opens the equation menu.
- Selecting a comment outlines the text it is about, and Go to works on replies too.
- Screen readers say what a formatting shortcut did, such as "Bold On" or "Font 14 pt", in your interface language.
- Search results stay complete after a replacement is refused in a restricted document.
- Comment times no longer shift by an hour when daylight saving time has changed since they were written.
- Pointing at a button, font, size or colour on the floating toolbar shows the result on the selected text before you click.
- Thai, Chinese and other text in a chart or diagram set in a Latin font such as Arial shows its letters. It used to show empty boxes, on screen and in PDFs.
- New Window opens a full second window on the same document, with its own ribbon, caret, zoom and view. Typing and Undo work from either window, and closing the second one leaves the document open. In the web version it is still a second view inside the page.
- Pointing at a size in Insert › Table shows the table on the page before you click.
- Background pictures of table cells in OpenDocument files are shown, printed and kept when you save as OpenDocument. Word files can't store them.
- Markdown files keep reference links, the first number of a list, lists inside quotes and an item's further paragraphs, and HTML comments no longer show up as text.
- A list item with more than one paragraph stays one item in OpenDocument, HTML and Markdown files, so the numbers after it no longer start again at 1.
- English spelling follows the text's region: "colour" is marked in US English and "color" in British English, each with the right spelling suggested first. Canadian English has its own rules.
- Grammar checks for French (with Quebec's rules), Spanish, Indonesian, Gujarati and Hindi work without downloading anything.
- Automatic hyphenation breaks Hindi, Bengali, Tamil and other Indian scripts between syllables.
- A frame anchored to a page in an OpenDocument file keeps its page number when you save.
- Spelling dictionaries that use Hunspell's advanced affix rules now load.
- Charts and SmartArt are kept as pictures when you save as HTML, RTF or OpenDocument. They used to be missing.
- An equation's font colour is saved in Word files, and Font Color changes equations that came from Word.
- Selecting text across a whole table and copying it copies the table; cutting it removes the table.
- A table of figures finds captions whose label has two words, and new table styles show their banded rows and columns.
- Font names written as a list, as LibreOffice does, use the first font you have instead of being reported missing.
- Percentage-width tables in a header or footer continued from another section keep the width Word gives them.
- Very long, thin pictures keep their proportions at the size limit, header pictures stay where you drop them, and OpenDocument pictures keep the size stated in the file.
- Pasting several paragraphs keeps the background that the destination's style gives.
- A custom dictionary that is a link or read-only is refused when you choose it, and TIFF pictures that can't be shown are refused instead of leaving an empty frame.
- Text on screen is sharper: lines of text sit on whole pixels, and on Linux letter heights are fitted to the pixel grid as in other apps there. Line breaks, PDFs and prints don't change.
- A page reference to a bookmark that no longer exists prints and exports as "Error! Bookmark not defined.", in your interface language, instead of an old page number. References in footnotes and text boxes print the right page.
- Word files with Word 2003's indent rules start lines right after a picture, as Word does.
- A fixed-width font that isn't installed is replaced with the font Word would choose. Thai fonts keep their own replacements.
- Click the page margin beside a line to select it, double-click for the paragraph, triple-click for the whole document. Drag to select more lines.
- Read Aloud uses a voice for the language of each sentence, so Thai text gets a Thai voice where one is installed. On Windows, Thai text is no longer garbled before it is read. On Linux it also works with Speech Dispatcher.
- Drop Cap has a menu and a dialog for its position, font, number of lines and distance from the text. Pressing Enter after a drop cap starts a plain paragraph. Thai letters are now enlarged too, together with their vowel and tone marks.
- Picture watermarks in a header that starts with a table are centred on the page instead of sitting in the table cell, and pictures set to stay outside their table cell keep that setting when saved.
- Text in shapes from Word uses the shape style's colour, usually white on a dark fill, instead of black.
- OpenDocument files keep the space between headers, footers and the text, and whether columns are balanced.
- Text no longer runs off the page in a table row that starts a page and is taller than it.
- A table splits around pictures: it stops above one, goes on beside or below it, and carries on at the right place on the next page or column. Some documents may paginate slightly differently.
- Pasting a copied table into another table inserts its rows or fills the cells instead of making a table inside a cell. Use Paste as Nested Table for the old result.
- Footnotes stay on their page below an empty section break mark.
- Page number fields show the page they are really on, in the section's number format, and page references work in headers and footers.
- Check Accessibility finds more: low contrast, unclear link text, file names used as descriptions, blank paragraphs used as spacing, and headings made without a style.
- Borders on selected table cells apply to the whole block, and pressing the same side again removes it.
- Dropping several pictures at once keeps them all, and pictures, charts and SmartArt fit the table cell, text box or column they go into.
- Change Picture keeps the new picture's own proportions.
- Picture corrections, colour and transparency always start from the original picture, so setting them back to zero restores it.
- Comparing a document with its own saved copy no longer reports formatting changes, including in Thai and Arabic text.
- Text deleted with Track Changes inside a field result stays a tracked deletion when a Word file is opened.
- Copying a column block now reaches the system clipboard, and updating thousands of citations is fast.
- Search results stay on the right words while you edit.
- Highlighted text is readable in dark mode, and dimmed headers have an even tone.
- Tables of figures and indexes saved by Word update in place instead of being added twice, and drawings hidden in Word stay hidden.
- Fixes: a crash when demoting a list item with an invalid level, drawings dragged to another page, split rows of exact height, and Windows device names in file paths.
- Page and column ends are closer to WordCraft: a caption stays with its table when the first row has a thick border, rows leave room for the border under them, kept rows move with their header row, balanced columns keep a paragraph's end with the next paragraph, and centred or bottom-aligned cells line up in rows split across pages. Some documents may paginate slightly differently; .docx files are unchanged.
- Page layout is closer to WordCraft around section breaks, Keep with next, footnotes that continue on the next page, line spacing of mixed fonts, justified text, floating tables and vertical text in table cells. Some documents may paginate slightly differently; .docx files are unchanged.
- Pictures in front of or behind text count when a table cell is centred or bottom-aligned.
- A single release workflow now builds Windows x86, Windows x64 and Linux packages from the same source commit and publishes them together with checksums.
- Release builds no longer require Google Drive or OneDrive OAuth Client IDs in repository variables; users can configure connections later in Trust Center.
- Outline, Shadow, Emboss and Engrave text effects are now shown on screen, in print and in PDF.
- Inserting or deleting table columns and cells is tracked with Track Changes on, and can be accepted or rejected.
- Text wraps around pictures placed above their anchor paragraph, and tabs beside pictures land where they should.
- Numbered lists in headers and footers count once per page.
- Hidden cell marks, skipped table columns, rotated pictures in cells and equations on fixed-height lines take the right amount of room. Some documents may paginate slightly differently.
- Radar and bubble charts are drawn, and charts from Word show their markers, smooth lines, axis titles, label positions and number formats.
- Tracked row and cell insertions and deletions are kept in .docx files, listed in the reviewing pane, and can be accepted or rejected. With Track Changes on, inserting or deleting rows is now tracked.
- Shapes show the theme's gradient fills and their group's fill, and locked canvases are shown.
- Drawing colours follow every colour adjustment in the file, so some shapes may look slightly different.
- Page layout is closer to Word: columns, table widths, captions kept with tables, paragraph borders, footnotes at section ends and tall headers. Some existing documents may break lines or pages in different places.
- A merged cell that runs over a page break closes at the foot of the page and goes on, with its fill, on the next.
- List items in a table under a kept caption are no longer counted twice, and text no longer runs over section endnotes or beside a short drop cap.
- Arabic letters stay joined where the formatting changes inside a word. Russian and Arabic list numbering shows letters.
- The caret is as tall as the text, whatever the line spacing.
- The reading view shrinks wide tables and pictures to fit the column.
- Lines can have arrowheads at both ends, in five kinds and three widths and lengths, from the Outline menu.
- Put a picture behind every page, tiled or stretched, from Design › Page Color. It shows on screen, in print and in PDF.
- Six more shapes, heavy and long underline styles, custom dashes, and Word's horizontal lines.
- Brightness, contrast and transparency set on a picture in Word show and are kept.
- Page Setup can put the gutter at the top. Links can have a ScreenTip. A line break can start below wrapped objects.
- Citation sources can name an organisation as author, and a translator.
- Hide spelling or grammar marks for one document in Options › Proofing.
- Word files that embed a web page, RTF, plain text or another Word document (as report generators write) open with that content in place.
- Word ink, Office 2016 charts, signature lines, links on pictures, tracked equations and mail merge data sources are kept when you save a Word file.
- Watermarks from Word keep their size, and their text fills its box on screen and in PDF.
- Table styles show even bands, corner cells and per-region alignment. A style that sets no band size shows no bands, as in Word.
- Removing personal information also cleans the building blocks and people list kept in a Word file.
- OpenDocument files keep footnotes, comments, tracked changes, fields, equations and sections when you open and save them.
- RTF files keep comments, notes, tracked changes, sections and right-to-left text. Thai text in older RTF files opens correctly.
- Plain-text copies end with the document's footnotes and keep page and column breaks.
- Put two open documents side by side, or open any document in its own window, and edit both.
- Set As Default saves to a Normal template (`Normal.dotx`) that new documents start from.
- Text in a rotated text box turns with the box, on screen and in PDF. The caret and selection follow it.
- Size, rotate, fill, outline and style several selected pictures or shapes at once, in one undo step.
- Compare keeps each side's formatting, fields, footnotes, equations and pictures.
- PDFs tag tables, links and pictures for screen readers, and Thai and right-to-left text copies out in reading order.
- A new shape goes beside the selection instead of replacing it.
- A picture's style, border or effect replaces the last one instead of stacking on it.
- Floating pictures and shapes appear on the page their text line is on, and text there wraps around them.
- Lines break after a slash before Thai text, and after every space, as in Word.
- A page number that doesn't fit in a table of contents moves to the next line with its dots.
- Word count splits at long dashes and counts each Chinese and Japanese character.
- Page numbers in lists of figures and tables are right after Update All.
- Unsaved work replaced by another document stays recoverable.
- Changes to a style's definition are tracked. The Reviewing Pane names the style, and you can accept or reject each change. They are kept in Word files.
- Tracked cell merges and splits in Word files are listed, can be accepted or rejected, and are kept when you save.
- Accept, Reject and Go to in the Reviewing Pane act on exactly the change you click, also when several start at the same place.
- Text with tracked changes copied into another document keeps the name of the person who made each change.
- Linked text boxes sized as a share of the page or a margin divide their text at the size they show at.
- Open several documents at once. New, Open, templates, mail merge, envelopes and labels no longer replace the document you are working on. Switch with View › Switch Windows. Close closes only the document shown, and quitting asks about each unsaved one.
- Every open document has its own recovery copy, and a restored copy opens beside your work.
- Doc4Me won't save a document over a file that is open as another document.
- Edit a Markdown file as text with View › Markdown. Saving an unedited Markdown file keeps it byte for byte.
- Selecting into or across a table takes whole cells and rows, as in Word. Triple-click selects a cell.
- Comments and tracked changes in headers, footers, notes and text boxes are listed, and Next, Previous, Accept and Reject reach them. Table and section formatting changes are tracked too.
- Symbols from Wingdings, Symbol and similar fonts keep their font when you change the font of the text around them.
- Page numbers and other text set with alignment tabs in headers and footers from Word sit where Word puts them.
- Pictures, shapes and text boxes sized as a share of the page or a margin show at that size and keep it when saved.
- Pages with justified vertical alignment spread their paragraphs from top to bottom margin. Before, they were centered.
- Cutting across table cells keeps exactly the text that was removed.
- Objects placed above a paragraph may move in documents where another object pushes its first line down, to match Word.
- Word files remember their zoom.
- Insert WMF and EMF pictures.
- Find and Replace match across paragraphs, with wildcards or regular expressions.
- RTF files keep tracked changes, headers and footers, and Thai text in older encodings. HTML and `.mht` files in older encodings open correctly.
- Files open by what they contain, even with the wrong extension.
- Copy an equation as MathML for other apps.
- Contents, index and citation page numbers are right in every view, in print and in exports.
- Bold Thai table headers stay bold in Word.
- Fixed text lost from text boxes inside nested groups, a caret that vanished inside hidden deletions, and headers mixed up by Text from File.
- Rows with an exact height, and right-to-left tables with uneven cell margins, now match Word. Some documents may paginate differently.
- Recovery files are smaller. Earlier Doc4Me builds can't read recovery files or JSON documents saved by this one.
- Typing follows Word more closely: AutoCorrect, smart quotes, automatic lists, border lines, and Tab and Backspace with indents.
- A word gets its spelling squiggle only once you leave it.
- Ctrl+Enter puts the page break in its own paragraph.
- Arrow keys skip hidden tracked deletions, follow vertical text and step into equations. Page Up and Page Down move a page in Draft, Web Layout and Outline.
- New tables fit the column they are inserted in and take the font and direction of the text there.
- Edit a link's text to display while text is selected.
- Built-in multilevel lists number every heading, including ones added later.
- Paragraph spacing given in lines is kept when you open and save a Word file. Before, it was dropped.
- Table formulas and SEQ, SET and document property fields give Word's results, with the number format of your region.
- Multilevel lists count like Word: a list that starts at a lower level counts its parent levels, and lists set to restart after a section break do.
- Commands that change nothing no longer add an undo step or mark the document unsaved.
- Watermarks are now saved in DOCX files. Before, a watermark added in Doc4Me was lost on saving.
- With Track Changes on, deleting table cells, rows, columns or whole tables, and changing case, can be rejected. Before, those changes were final.
- Locked content controls also hold against changing case, unlinking fields and deleting table rows.
- Tables of contents, indexes, tables of figures and page cross-references show page numbers as the section does, such as ii, ข or ๑.
- Insert › Text › Stamp adds Thai office stamps, with your unit's name, place and ink color. Save, export and import your own.
- Color emoji are drawn in color.
- STYLEREF fields in headers and footers show the page's heading. Equations in HTML files stay equations.
- Long documents scroll more smoothly and use less memory.
- Increase and Decrease Font Size step each part of mixed text from its own size.
- Finding ' or " also finds the curly forms.
- OpenDocument text files can be saved and opened with a password. Added `.ott` templates and flat `.fodt` files.
- Older password-protected `.doc` files open with their password, and their title, author and dates are read. `.xls` workbooks work as mail merge recipient lists.
- Print several pages per sheet or a booklet, choose the paper to scale to, and cancel a job before it reaches the printer.
- AutoCorrect fixes two initial capitals and accidental Caps Lock, and turns a double space into a period. Each has its own switch.
- Task panes can be docked on either side or left floating. Focus hides the Ribbon until you ask for it.
- Options now set wheel and touchpad speed, what the status bar counts, whether Doc4Me starts on File › Home, and the display server on Linux.
- Embedded files can be opened with an app you choose on Linux and Windows. Programs and files with macros can only be saved.
- Pasting adjusts the spaces around words and sentences, as Word does. Turn it off in File › Options › Advanced.
- Text files and recipient lists in older encodings, including Thai windows-874, are detected.
- Quick Parts and AutoText saved in a document are now stored as a Word glossary, and the ones in files from Word are listed. Earlier Doc4Me builds do not see entries saved this way.
- Removing a language pack also deletes the files Doc4Me downloaded for it.
- Your dictionary can live in a text file shared with other programs.
- Compare keeps fields live, so they can still be updated, and keeps pictures that sit beside edited text.
- Paragraphs set to keep with next move to the next page together when they fit on one page, however many there are. Longer runs break at the bottom of the page. Some documents may paginate differently.
- Ctrl+Enter (Cmd+Enter on macOS) sends a comment reply. Enter starts a new line.
- When several copies of Doc4Me run at once, closing one no longer overwrites the settings and recent files of the others.
- Going into an existing header or footer no longer marks the document as changed.
- Shape gradients, dashes and line caps are kept in DOCX files.
- On network folders that refuse to replace a file, saving moves the previous version aside first and puts it back if the save fails.
- Script commands accept the options that WordCraft's do. Existing scripts keep their defaults, except paste spacing, and except that saving a password-protected document in a format without passwords is now refused unless you write a copy.
- Typing right after clicking a Ribbon tab goes into the document again.
- Radio button groups: pick one choice per group. They are kept in OpenDocument files. Word and RTF files cannot hold editable groups, so saving to them is refused; File › Export asks first, then writes a Word copy with locked labels.
- Text boxes, text in shapes, and right-to-left paragraphs and tables are kept in OpenDocument files. Text boxes were dropped before.
- Convert Text to Table and Convert to Text open dialogs with the separator, column count and AutoFit choices.
- Split Cells starts from your selection and explains a row count it cannot use.
- Body text and floating tables keep clear of pictures and tables anchored in headers and footers. Documents with these may paginate differently, as may documents set in Helvetica, whose line height now matches Arial.
- The highlighter stays off in documents you cannot edit, and says why when it turns itself off.
- Backgrounds in pasted or opened HTML stay on the paragraph or text they belong to.
- Fit One Page explains why a document cannot be reduced.
- Not yet tested on real devices: Open With on Windows and Linux desktops, Wayland, network shares, and cancelling on a physical printer.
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
