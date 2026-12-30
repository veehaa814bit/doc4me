# Localization parity with Microsoft Word

> **Last reviewed:** 2026-12-22 · **Last updated:** 2026-12-30 · **Change:** The window is mirrored in the five right-to-left languages, which no longer warn. Before: Interface text is shaped and ordered; the 14 Indic languages no longer warn. Before: One new message, translated into Thai, Russian, Hungarian and Turkish. Before: 355 more texts translated into Russian, Hungarian and Turkish each. Before: The reasons commands and files give are translated (450 new keys in Thai, Russian, Hungarian and Turkish; English elsewhere). Before: Titles, comments and lists in Chinese, Japanese and other scripts the interface fonts lack borrow an installed font, and language packs can be searched and are sorted for the language of the interface. Before: Compare and Combine work word by word in Thai, Lao and Khmer; new documents in a Brazilian Portuguese, Czech, Turkish or Italian interface start in that language. Before: Right-to-left paragraphs in Modify Style and the floating toolbar, the spelling heading of the right-click menu in the language of the interface, and a decimal comma in the size of a bullet. Before: About 90 refusals of the engine and about 190 labels of menus and panes translated into Thai, Russian, Hungarian and Turkish, and a test that finds labels missing from the catalogs. Before: 9,060 interface entries that were still English translated in 55 languages; Thai has only names left in English. · **Target:** Microsoft Word (Microsoft 365) for Windows

Every culture row of the readiness catalog now has a registered interface catalog: 22 catalogs
were added in November 2026 as AI-generated drafts (among them Hindi, Arabic, Korean, Persian, Urdu,
Pashto, Hebrew and the Indic languages), and the latest official Windows run 43804632296 reports 95/95.
They still need native-speaker review.

Interface languages, script support and proofing per language. How translation works (catalog
format, adding a language, clean-room rule): `crates/ui-egui/src/i18n/mod.rs`.

**Dimension: ~45% (estimated), 60–100 h to full for the twelve key languages**, mostly
native-speaker review (human) and right-to-left/shaped interface rendering. This estimate is
separate from the readiness check: Windows run 43804632296 on source `093eaba` (report commit
`15584f5`) records 95/95 culture rows passing the catalog key-row coverage rule. The check does not
distinguish translated values from English-identical values and does not assess meaning or
native-speaker quality. Bundled OFL Noto fallbacks cover every registered script (including a Hangul
subset). Interface text is shaped and ordered by egui 0.37, Indic and right-to-left scripts included. For the five
right-to-left languages (ar, fa, he, ps, ur; `RIGHT_TO_LEFT`) the window is laid out from the right.

## What Word ships (measured by listing the bundle)

- **30 interface languages** (31 `.lproj` folders incl. Base): ar, cs, da, de, el, en, en-GB, es,
  es-MX, fi, fr, fr-CA, he, hu, id, it, ja, ko, nl, no, pl, pt (BR), pt-PT, ru, sk, sv, th, tr,
  zh-CN, zh-TW. Arabic and Hebrew get a mirrored interface. No Hindi or Vietnamese interface on Mac.
- **120 proofing tools** (`SharedSupport/Proofing Tools`): spellers for ~50 languages, grammar
  checkers for ~20, hyphenators for ~16, thesauri for ~20.

## What Doc4Me ships (measured)

- **91 interface choices** are registered in `crates/ui-egui/src/i18n/mod.rs`: English source plus
  90 TSV catalogs. One TSV is the English UK catalog (`en-gb`); the other 89 are non-English
  language catalogs, each with about 4,710 interface keys (2026-12-29; the per-language counts of
  3,034 below were measured earlier). 26 registered catalogs are AI-generated
  drafts that require native-speaker review (Igbo, Setswana, Wolof, Yoruba and the 22 added in
  November 2026); key presence counts them without measuring their quality. The 95-row readiness
  catalog maps cultures to these files: Windows run 43804632296 reports 95/95 passing rows.
  `LANGUAGES` is authoritative for choices and locale matching; `languages.tsv` is the separate
  readiness denominator.
- `cargo xtask readiness` parses unique catalog keys and compares key sets, not non-English
  values. These key counts cannot be described as the share of strings
  translated. Some values remain English, and the readiness result is not a translation-quality
  score. Native-speaker review and script/UI verification remain open.
- `every_tab_and_command_is_translated` checks key presence for ribbon tabs, command labels and
  ribbon locations; it does not establish translation accuracy.
- **Proofing: English, Polish and Thai** (Thai: spelling only), chosen per run from its language (`w:lang`, resolved through
  the styles; Review › Language and the status bar set it). Languages without proofing tools get
  no spelling or grammar marks (as in Word without the language's tools) instead of being flagged
  as English. Detail in [Proofing per language](#proofing-per-language).
- Document scripts: shaping via HarfRust (HarfBuzz port) for every script; bidi (UAX #9) and Arabic
  shaping tested (#207); IME on all desktop platforms (winit fixes pending, #155–#164).

## The twelve key languages

The table reports catalog key rows. “English-identical” counts values exactly equal to their
English source; this is mechanical, not a quality score (some shared terms and proper names may be
intentional). No non-English catalog has native-speaker review recorded here. `full` requires
translation, correct rendering/editing and review; `partial` means work remains. Hours are
estimates, excluding the shared items below.

| Language | Code | Parsed unique keys / values exactly equal to English source | Dialogs / tooltips / help | Script support | Native review | Status | Hours to full |
|---|---|---|---|---|---|---|---|
| English | en | English source (3,034 keys) | ✅ | Latin ✅ | yes | **full** | 0 |
| Simplified Chinese (Mandarin) | zh-hans | 3,034 keys; 77 values exactly equal English source | most; newer panes English | CJK ✅, IME ✅; Windows UI font fixed (#248); interface font chain covers every catalog character, installed CJK font after the embedded ones when it doesn't, PingFang found on macOS 12 (#486); font list by Chinese names (宋体, 微软雅黑, #505); no vertical text | no | partial | 3–5 |
| Spanish | es | 3,034 keys; 104 values exactly equal English source | most | Latin ✅ | no | partial | 1–2 |
| Hindi | hi | 3,034 keys; 46 values exactly equal English source (AI draft) | most | Devanagari shaping in documents via HarfRust, untested; interface text shaped (screenshot checked); no hyphenation | no | partial | 3–5 |
| Arabic | ar | 3,034 keys; 35 values exactly equal English source (AI draft) | most | documents: shaping, joining, lam-alef, bidi ✅ (#207); no kashida; interface text shaped and ordered, window mirrored | no | partial | 5–7 |
| French | fr | 3,034 keys; 160 values exactly equal English source | most; newer dialogs partly English | Latin ✅ | no | partial | 1–2 |
| Portuguese | pt-br / pt-pt | 3,034 keys each; 114 / 111 values exactly equal English source | most | Latin ✅ | no | partial | 2–4 (terminology and review) |
| Indonesian | id | 3,034 keys; 151 values exactly equal English source | ❌ | Latin ✅ | no | partial | 3–4 (terminology and review) |
| Japanese | ja | 3,034 keys; 78 values exactly equal English source | most | CJK ✅, IME ✅; no vertical text, ruby or document grid | no | partial | 3–5 |
| German | de | 3,034 keys; 149 values exactly equal English source | most | Latin ✅ | no | partial | 1–2 |
| Korean | ko | 3,034 keys; 38 values exactly equal English source (AI draft) | most | Hangul ✅; macOS Korean IME fixes pending (#163, #164) | no | partial | 2–3 |
| Vietnamese | vi | 3,034 keys; 103 values exactly equal English source | ❌ | Latin with stacked diacritics, untested | no | partial | 3–4 (script/UI verification and review) |

Outside those key-language rows, the registry has **78 catalog files**; this includes the English UK catalog. The eleven non-English key-language rows use twelve files because Portuguese has both `pt-br` and `pt-pt`. Registry membership and catalog key coverage do not guarantee translation quality; details should be checked against the source catalogs and human review.
Estonian uses the existing fonts, follows `et-EE` system locales, and is available in Options or
through `ui.language` with `{"value":"et"}`. The readiness parser sees 3,034 unique keys; translation accuracy
is not measured by readiness.
Estonian spelling, grammar, dates and document templates are not added by the interface catalog.
Turkish works the same way (`tr-TR` and `tr-CY` system locales, `{"value":"tr"}`) with 3,034
unique parsed keys, the same key set as the Russian catalog. Command search folds the Turkish dotted and dotless I (`italik` finds İtalik, `YAZI TİPİ`
finds Yazı Tipi) while English labels and ASCII command ids keep their usual matching. Turkish
proofing is not included; terminology and checks: [`localization-tr.md`](localization-tr.md).
Hungarian follows `hu-HU` system locales and `{"value":"hu"}`, with 3,034 unique parsed keys matching
the Russian catalog, including built-in style and citation style names. Hungarian proofing is not
included; translation accuracy is not measured by readiness. Terminology and conventions:
[`localization-hu.md`](localization-hu.md).

Polish and Thai are the only ones besides English with proofing tools (Thai: spelling only), and a
Polish interface writes new documents in Polish (`pl-PL`).

**Thai (`th`)**: an interface catalog (`th.tsv`, 3,034 unique keys as parsed by readiness across ribbon, dialogs, messages, built-in style names and equation gallery), chosen by `th`, `th-TH` and `th_TH.UTF-8` system locales or in File › Options; written from a 903-term glossary and a style guide (commands are verbs, labels nouns, Royal Society loanword spelling, ฟอนต์ for Font, one space between Thai and Latin or digits, Arabic digits in fields). New documents keep US English as their editing language, since Thai text is proofed whatever its language. Not yet reviewed by a native-speaking professional translator. Home › Font has Convert to Thai Digits and Convert to Arabic Digits (0–9 ↔ ๐–๙ in the selection; with Track Changes on, a revision). Thai documents: Sarabun (OFL, bundled) is the default
document and interface font, so Thai draws the same everywhere, shaped through HarfRust with its
mark stacking (`layout::tests_complex::thai_is_drawn_with_the_bundled_sarabun_by_default`). Thai,
Lao and Khmer lines wrap between dictionary words (ICU4X, `doc::cluster::dictionary_breaks`), and
double-click, Ctrl+arrows and the word count use the same word boundaries; tone marks and ์ stay
inside their word. Desktop includes the four TH SarabunPSK faces and uses them for TH Sarabun New
when the requested font is unavailable; an installed or document-supplied TH Sarabun New takes
precedence. Where neither family is available, Sarabun is scaled to their letter height and set
on measured advance widths, kerning and 1.331 em line spacing (`fonts::thsarabun`); the other Thai
document fonts are drawn with Sarabun at its own size, and when an
opened document uses TH SarabunIT๙ and the computer doesn't have it, a notice says the
document is shown with Sarabun (`cmd::file::unmatched_fonts`). Single line spacing follows Word
for Windows (OS/2 win metrics plus external leading: Sarabun 1.853 em). Thai digits, ฿ and
Thai/Khmer punctuation stay with the word before them (no line starts with ๒ or ។). A document made
here is saved to .docx with its complex-script font, size and weight spelled out (`w:cs`, `w:szCs`,
`w:bCs`, `w:iCs`), so Word shows its Thai text the same; a .docx from Word keeps its own. List
labels draw Thai digits (๑ ๒ ๓), letters (ก ข ค ง, without ฃ ฅ ฆ) and counting words (หนึ่ง สอง …
สิบเอ็ด ยี่สิบเอ็ด … หนึ่งร้อยเอ็ด), all three offered in the Numbering menu and Define New
Multilevel List.
Thai Distributed alignment spreads full lines between characters. Text boxes in the interface
leave room for tone marks raised over upper vowels (ที่, น้ำ). Thai proofing marks only what is
certainly wrong (see the table below).

## Proofing per language

| Language | Spelling | Suggestions | Grammar | Hyphenation |
|---|---|---|---|---|
| English (`en`; text with no language is US English) | Moby word list (public domain, ~160k words) with inflection rules; ~280 American/British pairs decide which spelling is right in US, Canadian and British-spelling English (`assets/spelling/en-variants.txt`) | edit distance | repeated word, `a`/`an`, sentence capital, space before punctuation, double space | Moby dictionary, our Liang patterns, heuristic |
| Polish (`pl`) | The Hunspell `pl_PL` dictionary installed on the system (OS package, Homebrew, LibreOffice, or the `DOC4ME_DICTIONARIES` folder; not bundled, so no Polish spelling marks without it), read at runtime by a Hunspell-style affix engine (`crates/proof/src/affix.rs`); names capitalized, compounds part by part, `Kennedy'ego` | missing diacritics first (`zolw` → `żółw`), the dictionary's confusion table (`żeka` → `rzeka`, `chuśtawka` → `huśtawka`), missing space (`napewno` → `na pewno`), one typo, then a stem scan within two typos | Polish messages: repeated word, space before punctuation, double space, sentence capital (knows `np.`, `r.`, initials, ordinals, dialogue dashes), missing comma before `że`/`który`/`ponieważ`/`gdyż`/`aby`/`żeby`/`jeśli`/`jeżeli`/`gdyby`/`lecz` (not after `mimo`, `chyba`, `tak`, prepositions…), `we`/`ze` (`we wtorek`, `ze szkoły`), doubled punctuation | TeX Polish patterns (Kołodziejska, Jackowski, Ryćko; MIT option) with their 20 exception words; a Polish syllable heuristic for letters outside the alphabet |
| Thai (any Thai text, whatever the run's language) | Precision first: characters typed in an order no Thai word has (เเ for แ, ํา for ำ, a tone mark or ์ before the vowel, a tone mark after ำ, a doubled mark, two tone marks) and common misspellings marked only when ICU4X's dictionary sees them as a whole word (`assets/spelling/th-misspellings.tsv`: อนุญาติ, กระเพรา, อีเมล์…); unknown words are never marked | the word typed in order; the Royal Society spelling | — | — (Thai isn't hyphenated; lines wrap between words) |
| French, Spanish, Indonesian, Gujarati, Hindi | From the installed pack | From the installed pack | Built in: typography, repeated words, elision, inverted marks, vowel signs and script mistakes, by language (`crates/proof/src/{fr,es,id,gu,hi}.rs`) | Pack patterns; Gujarati and Hindi by syllable without one |
| Devanagari, Bengali, Gurmukhi, Gujarati, Odia, Tamil, Telugu, Kannada, Malayalam scripts | From the installed pack | From the installed pack | (as above) | By akshara (`crates/proof/src/indic.rs`), unless the pack knows the word |
| Installed language pack | 75 downloadable Hunspell dictionaries with regional variants, selected by the run’s language | From the active Hunspell dictionary | Built-in rules for supported languages | Matching patterns in 68 packs |
| Other languages without an installed pack | — | — | — | Existing English fallback patterns |

Measured with the SJP.PL dictionary: every one of the ~4.5 million forms an independent expansion of its affix file
produces is accepted, and 200,000 one-edit mutations that aren't words are all rejected; a check
takes ~1 µs, a suggestion list 1–35 ms (release build). A Polish thesaurus, Polish-specific AutoCorrect and Word's style and clarity refinements remain open.

Italian (`it`, #594) follows `it`, `it-IT` and `it-CH` system locales. Its catalog has every key of
the others plus 51 strings that are wrapped in `tl!` but were in no catalog yet (File › Info
properties, the File › Home greeting, list levels, Equation tab gallery and tooltips). Ribbon tabs,
groups and command names use the names Italian Word users know (feature names, as `AGENTS.md`
allows). Italian spelling is available through its Language Pack.
## Shared work (not in the per-language hours)

| Item | Hours | Notes |
|---|---|---|
| Wrap the remaining English literals in `tl!` and translate them in every catalog | 4–6 | Makes the six partial languages full except script items |
| Mirrored (right-to-left) interface for Arabic and Hebrew | 15–25 | Ribbon, panes, dialogs, rulers |
| Vertical text, ruby, document grid (Chinese, Japanese, Korean) | counted in [layout-parity.md](layout-parity.md) | |
| Proofing dictionaries, grammar and hyphenation for the 11 non-English key languages | 20–40 | Open dictionaries only (licence check per dictionary); issues #25, #40, #100. Per-run languages, the Hunspell-style affix engine and the TeX pattern reader landed with Polish, so a language with an open Hunspell dictionary and hyphenation patterns is mostly data plus grammar rules |
| Native-speaker review of every catalog | human | None reviewed yet |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-30 | minor | Mirrored window for the five right-to-left languages; the warning is gone and Automatic can pick them; one message removed |
| 2026-12-30 | minor | egui 0.37 shapes and orders interface text; Indic languages no longer warn and Automatic can pick them; the five right-to-left languages warn until the window is mirrored; 2 new keys |
| 2026-12-29 | trivial | 1 new key: why Move Text refuses whole cells |
| 2026-12-29 | minor | 355 texts that were still in English translated into Russian, Hungarian and Turkish each, as AI drafts; 8 new keys for Printer Properties |
| 2026-12-29 | minor | Reasons a command, file, font or download gives are looked up in the catalogs, with the names and numbers in them kept; 450 new keys, translated into Thai, Russian, Hungarian and Turkish as AI drafts |
| 2026-12-29 | minor | Titles, comments and lists in Chinese, Japanese and other scripts the interface fonts lack borrow an installed font, and language packs can be searched and are sorted for the language of the interface |
| 2026-12-29 | minor | Compare and Combine work word by word in Thai, Lao and Khmer; new documents in a Brazilian Portuguese, Czech, Turkish or Italian interface start in that language |
| 2026-12-29 | minor | Right-to-left paragraphs in Modify Style and the floating toolbar, the spelling heading of the right-click menu in the language of the interface, and a decimal comma in the size of a bullet |
| 2026-12-29 | minor | About 90 refusals of the engine and about 190 labels of menus and panes translated into Thai, Russian, Hungarian and Turkish, and a test that finds labels missing from the catalogs |
| 2026-12-29 | minor | 9,060 interface entries that were still English translated in 55 languages, most from craft-i18n (`fa24f0d`; partly AI-drafted, not reviewed here by native speakers). Thai has only names left in English; Russian, Hungarian and Turkish have about 400 entries left, the others 550 to 1,000 |
| 2026-12-27 | minor | Regional English spelling, built-in grammar for French, Spanish, Indonesian, Gujarati and Hindi, and syllable hyphenation of nine Indian scripts (follows WordCraft; not reviewed by native speakers) |
| 2026-12-22 | minor | Recorded 75 downloadable dictionaries and 68 sets of hyphenation patterns. |
| 2026-12-16 | minor | Desktop includes four TH SarabunPSK faces and substitutes them for an unavailable TH Sarabun New. |
| 2026-11-16 | minor | Windows run 43804632296, engine 093eaba, report 15584f5: 199/220 page counts (zenodo-067 and zenodo-115 newly match after the Overpass line and Garamond metrics), 104/220 boundaries, 93.4% overall / 95.3% without deferred; no newly failing row versus report 3fca7cd. Criteria, corpus, exclusions and deferred unchanged. |
| 2026-11-16 | minor | Windows runs 43794297193 (engine 02a6aa9: 195/220 pages, govuk-068 and zenodo-091 newly match) and 43796305956 (engine df4f160, report 3fca7cd: 197/220 pages, 103/220 boundaries, zenodo-156 and govuk-043 newly match), 93.3% overall / 95.2% without deferred; no newly failing row in either. Criteria, corpus, exclusions and deferred unchanged. |
| 2026-11-16 | minor | Windows run 43792165925, engine 6d4976c, report 5f362a3: 193/220 page counts (zenodo-082 newly matches after the Cambria Math line fix), 102/220 boundaries (zenodo-032/073/082 newly match), 93.2% overall / 95.1% without deferred; no newly failing row versus report 7e50321. Criteria, corpus, exclusions and deferred unchanged. |
| 2026-11-16 | minor | Windows run 43785505707, engine 55d0c37, report 7e50321: 192/220 page counts (govuk-036 newly matches after the restart-recto fix), 99/220 boundaries, 93.0% overall / 94.9% without deferred; no newly failing row versus report b6e1076. Criteria, corpus, exclusions and deferred unchanged. |
| 2026-11-16 | minor | Windows run 43776538181, engine e00daf1, report b6e1076: 191/220 page counts, 99/220 boundaries, 93.0% overall / 94.9% without deferred; zenodo-136 newly matches, no newly failing corpus row. Prepare v1.1.4 refresh with unchanged criteria. |
| 2026-11-15 | minor | Update current readiness documentation; publication cancelled by user. Windows run 43727351543 (f01f7b6, report 4d70b3c): 93.0% overall / 94.9% without deferred, pages 190/220, boundaries 99/220; bilingual blockers match; no criteria/exclusion changes. |
| 2026-11-10 | minor | Windows run 42836913553 measured `1352238`; report commit `8fc9173`: 92.2% / 94.1% without 22 deferred, page counts 174/222, boundaries 95/222 and languages 95/95 (22 AI-drafted catalogs added, awaiting native review). Release 1.1.3. |
| 2026-11-11 | minor | Windows run 42961322752 measured `9abf2d6`; report commit `1df7aae`: 92.2% / 94.1% without 22 deferred, page counts 175/222 (zenodo-103 now matches Word: table text no longer snaps to the document grid unless `w:adjustLineHeightInTable` is set), boundaries 95/222 and languages 95/95. v1.1.3 was deleted and released again from the latest code, adding the nested-table depth cap (18), control/MCP refusal to discard unsaved work, shared undo style sheets, the AccessKit focus guard, the Font spacing ▲▼ arrows and an About window that names the developer instead of linking the source. Headline numbers refreshed (503/503 catalog, 729 commands, 2,478 tests, 233,264 lines of Rust; 3,034 keys per catalog). |
| 2026-11-11 | minor | Windows run 43051188273 measured `bd2d2d6`; report commit `5292abd`: 92.7% / 94.5% without 22 deferred on 220 documents (zenodo-104 and govuk-003 excluded by owner decision: their reference PDFs aren't of their .docx); page counts 181/220, boundaries 99/220, languages 95/95. Changes since run 42961322752: theme fonts, Helvetica/Times substitution, bundled metric-compatible fonts (Carlito, Caladea, Arimo, Tinos, Cousine; OFL 1.1) behind the platform's own fallbacks, mode-14 page-break mark, page numbering from 0, continuous sections below floats, digit-hyphen line breaks, grid in tables, Font spacing ▲▼ at 0.1 pt. v1.1.3 was deleted and released again from this code. |
| 2026-11-07 | minor | Windows run 42334133340 measured `1868cb4`; report commit `ed787f9` confirms 91.3% / 93.2% without 22 deferred, page counts 174/222, boundaries 96/222 and languages 72/95, unchanged from the preceding official report. |
| 2026-11-07 | minor | Corrected 13 file-filter translations and validated literal glob patterns; language coverage remains72/95. |
| 2026-11-07 | minor | Corrected 13 translated file-filter labels in Wolof, Igbo and Kinyarwanda. Catalog validation now preserves literal glob patterns, including Unicode suffixes and multi-part extensions, while allowing reordered alternatives. Official language coverage remains 72/95; no unreviewed candidate was registered. |
| 2026-10-25 | trivial | TH SarabunIT๙ no longer reuses TH Sarabun New's metrics: Sarabun draws it at its own size and opening the document says so |
| 2026-10-19 | minor | Thai interface catalog (2,433 entries, complete); Thai misspelling list grown to 105 pairs; review fixes (Thai/Latin words split for spelling, user dictionary clears typing-order marks) |
| 2026-10-16 | minor | Thai proofing (typing-order mistakes and common misspellings, Royal Society spellings suggested), Thai counting list numbers and Thai list kinds in the Numbering menu, TH Sarabun New/PSK/IT๙ drawn with Sarabun at their own size, widths and line spacing, Word for Windows single line spacing |
| 2026-10-15 | minor | Thai: digits and punctuation stay with their word, Thai letters skip ฆ (ก ข ค ง), complex-script values spelled out only when saving a document made here, interface text boxes keep raised tone marks |
| 2026-10-14 | minor | Thai documents: bundled Sarabun as the default font, dictionary word breaks for Thai, Lao and Khmer (lines, selection, word count), Thai list numbers, complex-script defaults for Word |
| 2026-10-11 | minor | Turkish interface catalog completed (2,325 entries, the same keys as Russian): equation gallery, built-in style names, watermarks, paper sizes and preview tiles; the interface audit checks Turkish too (#774) |
| 2026-10-11 | minor | Czech (`cs`) interface catalog added |
| 2026-10-11 | minor | Polish interface (13 languages) and Polish proofing: SJP.PL spelling with suggestions, Polish grammar rules, TeX Polish hyphenation; proofing language per run; dimension ~25% → ~27% |
| 2026-10-11 | minor | German interface catalog (#574): 2,021 entries covering the full zh-hans key set; locale, saved-preference and bundled-font tests; no German proofing |
| 2026-10-11 | minor | Italian interface catalog (#594), locale selection, saved preference and font coverage checks; count labels put the noun first so they read right at 1 |
| 2026-10-11 | minor | Font dialog sets the Asian text font (`w:eastAsia`) and the Latin text font separately; the Asian list holds the installed Chinese, Japanese and Korean fonts by their interface-language names (#505) |
| 2026-10-11 | minor | French interface catalog (2,033 entries, @pechnikov2026-star), `fr-*` system locales, saved preference and font coverage checks; no French proofing |
| 2026-10-11 | minor | Font list shows installed fonts by their names in the interface language (宋体 for SimSun in Chinese, Japanese and Korean names likewise) and finds them by either name; a Chinese, Japanese or Korean font is stored as `w:eastAsia` too (#505) |
| 2026-10-11 | minor | Chinese/Japanese interface fonts: a test checks every catalog character has a glyph; an installed CJK font follows the embedded faces whenever they miss one; macOS font asset folders searched for PingFang (#486) |
| 2026-10-10 | minor | Russian interface (#300; 1,524 entries, built-in style names shown translated; covers everything the interface audit finds) |
| 2026-10-11 | minor | Hungarian interface catalog (2,419 entries, built-in style names shown translated; covers everything the interface audit finds), locale selection, saved preference and font coverage checks |
| 2026-10-11 | minor | Turkish interface catalog (1,307 entries), locale selection, saved preference, Turkish casing in command search and font coverage checks; catalog sizes re-counted |
| 2026-10-11 | trivial | English spelling (#520): our supplement `assets/spelling/en-extra.txt` adds ~220 common modern words the Moby list lacks ("desktop", "download", "email"…) |
| 2026-10-10 | minor | Estonian interface catalog, locale selection, saved preference and font coverage checks; count labels put the noun first so they read right at 1 |
| 2026-10-10 | minor | Serbian (Cyrillic and Latin) interface merged (#250) |
| 2026-10-10 | major | First version: twelve-language table, catalog coverage measured, Word's 30 UI languages and 120 proofing tools listed |
