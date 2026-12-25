# Doc4Me roadmap

**Ribbon display · 2026-12-18.** Users can show the full 3-row Ribbon, compact controls into 2 rows, or hide commands and keep the tab strip in 1 row. The selection is saved, and the full layout is one menu choice away.

**Multi-object clipboard · 2026-12-17.** Copy/Cut processes each uniquely selected picture, shape or text box once. Ctrl+C/Ctrl+V regression coverage checks cross-document appearance and text box formatting; tables, equations and symbols retain their rich clipboard path.

**Release signing · 2026-11-25.** The manual Release workflow can sign Windows x86, x64 and ARM64 packages with Authenticode and notarize Developer ID-signed macOS packages. A signed release requires configured publisher credentials and environment approval. [Release setup](docs/releasing.md#code-signing-credentials)

**Positioned tables · 2026-11-24.** Preserving a fitting grid with turned labels and keeping a minimum-height row together at the page end brings zenodo-053 to 58 matching page boundaries on Linux. The 219-document comparison found one new pass and no newly failing corpus checks.

**Page-boundary follow-up · 2026-11-24.** Linux comparison for the last eight active boundary cases confirms fixes for govuk-036, govuk-047 and zenodo-003. The official Windows score comes from the Windows readiness workflow.

**Legacy table cells · 2026-11-18:** Counting the final empty paragraph in populated cells in compatibility modes before 15 restores all 23 boundaries in govuk-045. In the isolated Linux comparison the corpus improves 130→131/219 with unchanged page counts and no endpoint losses. [Audit](docs/readiness/legacy-table-cell-mark-2026-11-18.md).

**Form fidelity follow-up · 2026-11-18 (Windows confirmed):** Nested-table final marks, measured Verdana advances with Inter, and logical PDF words for metric fitting restore all boundaries in govuk-017 and zenodo-027. Local boundaries **128→130/219**, all counts unchanged (**216/219**); no previously passing document regresses. Exact comparison on 2,941 pages gives 23 endpoint gains and 3 losses inside already-failing zenodo-096/147, documented in the [audit](docs/readiness/verdana-nested-table-2026-11-18.md). Windows run **44224006895**, source `cedff9f`, confirms page counts **219/219** and boundaries **127→129/219** (90 failures), readiness **95.0% / 96.9% without deferred**. Criteria unchanged. The [govuk-018 phone-row investigation](docs/readiness/govuk018-phone-wrap-2026-11-18.md) isolates another extra line; it remains diagnostic, with no new pass claimed.

**Manual-break height follow-up · 2026-11-18:** A larger Shift+Enter break no longer raises preceding text; blank lines retain their own size. The 219-document comparison keeps all page counts and document endpoint results unchanged. This fixes visible geometry in govuk-024, not its remaining extraction-order failure. At that stage Windows had 92 boundary failures; no score improvement was claimed for the manual-break change. [Audit](docs/readiness/manual-break-2026-11-18.md).

**Boundary verification follow-up · 2026-11-17:** The Windows snapshot then was 219/219 page counts and 127/219 boundaries (run 44078179776, source `019b0ff`), with 92 boundary failures. Failed Poppler extraction now fails verification instead of matching a blank page. A 52-page audit of five remaining cases finds identical per-page word multisets but six endpoint-order mismatches; all five still fail. No renderer change or new score is claimed. [Audit](docs/readiness/extraction-order-2026-11-17.md).

**Initial table headers · 2026-11-17 (Linux verified; Windows pending):** Reserve the initial header/body prefix and keep its caption with it. All 219 document page counts stay unchanged; boundaries improve 119→120/219, only govuk-052 newly matching all nine pages. No previously passing document or page regresses; a first-word match within already-failing zenodo-173 page 15 is lost and documented. CI passes 6/6 (2,600 native passed, one existing ignored). Still 99 corpus-breaks failures. [Audit](docs/readiness/table-header-prefix-2026-11-17.md).

**Text-box AutoFit · 2026-11-17 (Linux verified; Windows pending):** Floating boxes retain `a:spAutoFit` and grow to show their complete text. Against engine `f352d1a`, all 219 documents keep their page counts; boundaries improve 118→119/219, only govuk-002 newly matching, with no previously passing document regressing. Corpus-breaks still has 100 failures; criteria and exclusions are unchanged. [Audit](docs/readiness/textbox-autofit-2026-11-17.md).

**Garamond metrics follow-up · 2026-11-16 (Windows confirmed):** [Audit, EN/TH](docs/readiness/garamond-metrics-2026-11-16.md): Garamond drawn by Tinos or Times New Roman takes the advance widths Word declares in zenodo-115/118 and Word's 1.125 em line. Linux page-count matches 197→198/220 against `3668e3c` (zenodo-115 10→9), boundaries stay 104/220; zenodo-118 still matches, no previously passing row regresses. Windows run 43804632296 (source `093eaba`, report `15584f5`) confirms 199/220 page counts and 104/220 boundaries, 93.4% / 95.3% without deferred, no newly failing row.

**Overpass line follow-up · 2026-11-16 (Windows confirmed):** [Audit, EN/TH](docs/readiness/overpass-line-2026-11-16.md): Overpass, every weight, steps 1.266 em as the original Word embedded in zenodo-067, not the pinned variable build's 1.536 em win metrics. Linux page-count matches 196→197/220 against `df4f160` (zenodo-067 12→11 with every boundary), boundaries 103→104/220; zenodo-069 33→26 (Word 24), zenodo-022 28→22 (Word 20, Word drew Calibri there); no previously passing row regresses. Windows run 43804632296 (source `093eaba`, with Garamond) confirms zenodo-067 newly matching.

**Symbol/Wingdings bullet line follow-up · 2026-11-16 (Windows confirmed):** [Audit, EN/TH](docs/readiness/symbol-bullet-line-2026-11-16.md): private-use Symbol/Wingdings bullets drawn by another face keep the symbol font's line, as Word draws them in the symbol font. Linux page-count matches 194→196/220 against `02a6aa9` (zenodo-156 3→2, govuk-043 26→24), boundaries 102→103/220; govuk-038 moves 47→45 (Word 46), no previously passing row regresses. Windows run 43796305956 (source `df4f160`, report `3fca7cd`) nevertheless confirms zenodo-156 and govuk-043 newly matching: 197/220 page counts, 103/220 boundaries, 93.3% / 95.2% without deferred, no newly failing row.

**Tab and box spacing follow-up · 2026-11-16 (Windows confirmed):** [Audit, EN/TH](docs/readiness/tab-box-spacing-2026-11-16.md): a tab no longer raises a line of text, and table cells/text boxes/frames separate paragraphs by the larger of space after and before, as the body already does. Linux page-count matches 192→194/220 against `6d4976c` (govuk-068 16→15, zenodo-091 12→11, both now Word's), boundaries stay 102/220; zenodo-022 moves 27→28 (Word 20), no previously passing row regresses. Windows run 43794297193 (source `02a6aa9`) confirms 195/220 page counts with govuk-068 and zenodo-091 newly matching and no newly failing row.

**Cambria Math line follow-up · 2026-11-16 (Windows confirmed):** [Audit, EN/TH](docs/readiness/cambria-line-2026-11-16.md): letters Caladea lacks (Greek) in Cambria/Cambria Math text keep Cambria's 1.172 em line instead of a fallback face's; installed Cambria Math is spaced the same way, as Word's PDF shows. Linux page-count matches 191→192/220 (only zenodo-082 6→5, Word 5) and boundaries 99→102/220 (zenodo-032/073/082); no regressions, all 440 hashes verified. Windows run 43792165925 (source `6d4976c`, report `5f362a3`) confirms 193/220 page counts and 102/220 boundaries, 93.2% overall / 95.1% without 22 deferred; only zenodo-082 (pages and boundaries) and zenodo-032/073 (boundaries) change, with no newly failing row.

**Page-number restart follow-up · 2026-11-16 (Windows confirmed):** [Audit, EN/TH](docs/readiness/restart-recto-2026-11-16.md): Linux page-count matches 190→191/220, only govuk-036 39→40 (reference40), other219 unchanged; all440 hashes verified. Its page endpoints match37/40, so boundary parity remains incomplete. Full CI 6/6 passed (2,557 native, one existing ignored); Windows run 43785505707 (source `55d0c37`, report `7e50321`) confirms 192/220 page counts with only govuk-036 newly matching and no newly failing row in the five corpus sets; boundaries stay 99/220, readiness 93.0% overall / 94.9% without 22 deferred. No criteria/exclusion/deferred changes.

**Blank cover panel follow-up · 2026-11-15:** [Audit, EN/TH](docs/readiness/page-float-2026-11-15.md): accepted Linux page-count matches 189→190/220, only zenodo-136 26→25 (reference 25), other 219 counts unchanged; 440 corpus hashes verified. Six focused floating-table tests and full CI 6/6 pass (2,555 native, one existing ignored); Windows run 43776538181 confirms 191/220 page counts and 99/220 boundaries. Official readiness is 93.0% overall / 94.9% without 22 deferred. No criteria/exclusion/deferred changes.

**Earlier font/section-marker study · 2026-11-15 (Windows confirmed):** [Font/section-marker audit](docs/readiness/latin-metrics-2026-11-15.md): prepared-font corpus page-count matches improve 187→189/220, with zenodo-095 and zenodo-149 newly matching and no page-count regression among previously passing documents. Full CI passes 6/6 (2,554 native tests; one existing ignored); prepared-font tests 83/83. ALSA development setup is repaired. Windows run 43727351543 confirms 190/220 page-count matches and 95.3% excluding deferred; no criteria, references, exclusions or deferred rows changed.

**Stage: alpha** · latest official readiness is **95.0%** ([`docs/readiness.md`](docs/readiness.md), Windows run 44224006895, 2026-11-18; source `cedff9f`, all 219 documents); **96.9% without 22 deferred rows**. Page-count checks pass 219/219 documents; page-boundary checks pass 129/219, leaving 90 boundary failures. All other dimensions pass without deferred rows. See the [bilingual blocker assessment](docs/readiness/blockers-2026-11-14.md). Catalog-key coverage does not establish translation accuracy; 22 catalogs remain AI drafts awaiting native-speaker review. Earlier dated snapshots below preserve their historical measurements.

> **Last reviewed** 2026-12-22 · **Last updated** 2026-12-22 · Added the WordCraft follow-up for document editing, display, proofing and export.

**2026-11-14 update:** The readiness report listed the non-passing layout rows with English and Thai blocker assessments. Earlier dated progress entries retain their historical values.

**2026-11-16 update:** Added manual Windows x86/x64 package workflows and a separate manual GitHub Pages Web App deployment workflow. The latest readiness measurement is Windows run 43804632296: 93.4% overall /95.3% without 22 deferred, pages 199/220 and boundaries 104/220. Current blockers were refreshed from this report; future Windows runs refresh blocker Markdown and TSV automatically.

**Windows verification · 2026-11-16:** [run 43804632296](https://github.com/veevie55/doc4me/actions/runs/43804632296), source `093eaba`, report `15584f5`: **93.4% รวม / 95.3% ไม่นับ 22 deferred**; 199/220 page counts, 104/220 page boundaries; 21 page-count and 116 boundary failures. Criteria, corpus/deferred/excluded counts and readiness rules are unchanged; the bilingual blocker files match this report.


Doc4Me aims for complete parity with Microsoft Word, then goes further on speed, openness and
agent control. This page is the summary; the assessment is
[`docs/target-app-parity.md`](docs/target-app-parity.md), the work list is
[`docs/gaps.md`](docs/gaps.md), and milestones and the current focus are in
[`docs/roadmap.md`](docs/roadmap.md).

**งานหลัง commit `552a0b6`:** วัตถุหลังตัวแบ่งหน้า, ลำดับซ้อน `wp:relativeHeight` และตัวแบ่งหน้าก่อน Continuous section อยู่ใน `CHANGELOG.md` (รุ่นที่ build จาก commit `c694538`); Windows run 43804632296 วัดโค้ด `093eaba` แล้ว ได้ 95.3% ไม่นับ deferred

**งานต่อ 2026-11-13:** แก้ contextual spacing เฉพาะเนื้อหาตาม ECMA-376: ช่องว่าง max(10,12)−10 เหลือ 2 pt แทน 12 pt; คงตัวเลือก additive spacing และพฤติกรรมตาราง/หัวกระดาษเดิม CI 6/6, native 2,508; Linux ครบ 220 ฉบับตรง baseline ทุกแถวทั้งห้าชุดตรวจ (189 pages / 103 boundaries) ผล Windows ล่าสุดคือ **94.8% ไม่นับ deferred**; เป้าหมาย 100% ยังไม่สำเร็จ ดู [spacing audit](docs/readiness/contextual-spacing-2026-11-13.md)

## Headline numbers (2026-11-15)

| Number | Value | Kind |
|---|---|---|
| Ribbon/menu catalog coverage | **504 / 504 (100%)** | measured (`cargo xtask parity` → [`docs/parity-checklist.md`](docs/parity-checklist.md), 2026-11-11) |
| **Feature breadth** (weighted, incl. dialog options, styles, languages beyond the ribbon) | **~80%** | estimated |
| **Ready for real work** (full target) | **95.0%** | latest official Windows report: run 44224006895, source `cedff9f`, 219 documents; 96.9% without 22 deferred rows. Pages 219/219; boundaries 129/219. |
| **Mainstream practitioner** | **~55%** | estimated: weekly-work depth × discounts for interaction (×0.93), stability (×0.90), file exchange (×0.90) |
| **Essentials user** | **~63%** | estimated: core-feature depth × discounts for launch (×0.90), discoverability (×0.95), opening received files (×0.92) |
| Remaining to **beta** | **~150–230 h** of Opus 5.5 agent wall-clock (gaps #1–#7) | estimated |
| Remaining to **full parity** with Word desktop | **~750–1,250 h** (70–80% parallelizable) | estimated |
| Commands / tests / code | 730 command specs · 2,566 test attributes · 238,736 Rust lines | measured by CLI and cargo xtask stats, 2026-11-15 |
| Releases | Builds are named by the commit they come from, not by a version number. A build may also be given a version number in its workflow form (shown in `--version`; separate About and file-name choices show the version, the commit, both, or neither, the About choice also for builds of older commits); the manual Release workflow (`release.yml`) tags `v<version>` and publishes a Release from `main` or a chosen commit with the platforms ticked (the earlier versioned releases and tags were removed from GitHub by 2026-11-16). Manual workflows build Windows x86/x64/ARM64, macOS, Linux, FreeBSD and Web App packages from a chosen commit, with file names carrying the commit, the version, both, or neither, as chosen. WordCraft upstream shipped builds on every platform | measured |

Hours are calibrated from this repo's PRs (equations #191: ~9.7k lines in ~5 h; `.doc` reader
#145: ~4.5k lines in ~10 h; layout fidelity PRs run 5–10× slower per line). The earlier "≈120–150 h
to 100%" (2026-10-06) left out localization, multilingual proofing, ecosystem, hardware, PDF Reflow
and `.doc` writing, and priced the DOCX corpus at 10 h; see
[methodology](docs/target-app-parity.md#methodology). The three readiness numbers, their weights,
discounts and the user evidence (120 issues from outside users, 4 praise, 0 "switched from Word",
~21 open core-path bugs) are in
[readiness numbers](docs/target-app-parity.md#readiness-numbers-full-mainstream-practitioner-essentials-user).

| Audience | Ready | Opus 5.5 agent wall-clock hours to ~95% | Work that dominates |
|---|---|---|---|
| Full target (ready for real work) | **95.0%** (latest official Windows report) | **~600–1,000 h** (70–80% parallelizes) | Pagination and document fidelity, 7 currently excluded dialogs, native-speaker review of 22 AI-drafted catalogs, and owner-deferred hardware/service checks; plus everything below |
| Mainstream practitioner | **~55%** | **~300–500 h** (~65% parallelizes) | DOCX real-world fidelity and preserving charts/SmartArt, pagination fidelity, formatting revisions, dialog depth, objects, stability |
| Essentials user | **~63%** | **~90–140 h** (~50% parallelizes) | Install/launch stability, opening files people send (corpus subset, chart fallbacks), native printing, picture handling, English spelling depth |

**Why alpha:** the core workflows (write, format, styles, lists, tables, references, review, mail
merge, open and save .docx) work end to end and ship in desktop packages. **Why not beta:** all 220 corpus documents open, remain stable and preserve their measured structure through save and reopen. The latest Windows run matches Word's page count on 188 documents and every page's first/last word on 99; all 95 catalog-key checks pass. Six formerly excluded dialogs are registered, 7 remain excluded, and 12 are deferred. The current generated report includes these source changes. All non-deferred shortcut rows pass. Language key coverage does not measure translation accuracy. Printing remains non-native. Gaps #1–#7 in [`docs/gaps.md`](docs/gaps.md)
are the beta list. All six core workflows pass the
[alpha gate](docs/roadmap.md#alpha-gate-core-workflows) end to end on macOS (checked in WordCraft, not re-run on Windows yet), with save and reopen;
the two partial ones (real-world .docx, printing) complete, roughly.

## By dimension

Parity is the earlier estimate; Measured is the latest official Windows `cargo xtask readiness`
report (run 43804632296 on source `093eaba`, report commit `15584f5`, 2026-11-16), which counts only
what its check sets cover ([`docs/readiness/README.md`](docs/readiness/README.md)). File formats, for
one, checks that real-world documents open and keep their text and make-up, not their formatting.
The current TSVs map 95/95 language rows and the dialog source maps 216/228 rows (12 deferred; 7
excluded); both counts match the report.

| Dimension | Parity | Measured | Hours to full | Doc |
|---|---|---|---|---|
| Features (depth) | 68% | 97.4% (run 43804632296: ribbon 504/504, dialogs 216/228; 12 deferred, 7 excluded; 100% without deferred) | 210–335 | [target-app-parity.md](docs/target-app-parity.md#feature-areas) |
| UI/UX fidelity | 65% | 98.6% (shortcuts 276/280; 4 deferred, 100% excluding them) | 65–100 | [ui-parity.md](docs/ui-parity.md) · [typing-parity.md](docs/typing-parity.md) |
| File formats | 60% | 100.0% (open 220/220, save and reopen 220/220) | 185–300 | [file-format-parity.md](docs/file-format-parity.md) |
| Layout and pagination fidelity | 55% | 68.9% (page count 199/220, page boundaries 104/220) | 90–145 | [layout-parity.md](docs/layout-parity.md) |
| Hardware | 40% | 37.5% (3/8; 5 owner-deferred) | 20–40 | [hardware-parity.md](docs/hardware-parity.md) |
| Localization | 27% | 100.0% (official run 43804632296: 95/95; catalog key presence only, not translation quality) | 75–120 + native review | [localization-parity.md](docs/localization-parity.md) |
| Performance | 75% | 100.0% (6/6) | 10–20 | [layout-parity.md](docs/layout-parity.md#performance) |
| Stability | 50% | 100.0% (corpus 220/220; hand checks 5/5) | 25–45 | [gaps.md](docs/gaps.md) (#3) |
| Platforms | 95% (beyond Word on Linux, BSD, web) | 100.0% (5/5 in official run 43804632296; ARM64 `plat-002` passed in run 42262956358) | 5–10 | this page |
| Ecosystem and plugins | Microsoft's systems (VBA, Office add-ins, OneDrive, co-authoring) out of scope since 2026-10-25; open replacements in place: macros, Doc4Me add-in catalog, synced folders (Nextcloud, Syncthing) | 83.3% (5/6; one deferred) | — | [gaps.md](docs/gaps.md) (#22) |
| AI features | beyond Word for external agents (MCP, CLI); no in-app AI provider (out of scope since 2026-10-25) | — (not weighted) | — | [gaps.md](docs/gaps.md) (#25) |

## Features

| Area | Parity | Hours |
|---|---|---|
| Typing, selection, clipboard, undo, find/replace | 85% | 8–12 |
| Character and paragraph formatting | 82% | 8–12 |
| Lists | 78% | 5–8 |
| Equations | 75% | 4–8 |
| Tables | 76% | 10–16 |
| Styles and themes | 74% | 8–12 |
| Review (comments, track changes, compare, protect) | 72% | 15–25 |
| View | 72% | 6–10 |
| Page layout and sections | 70% | 12–20 |
| Mailings | 70% | 6–10 |
| Headers, footers, page numbers, fields | 70% | 8–12 |
| References (TOC, citations, bibliography, captions, index) | 65% | 12–20 |
| Footnotes and endnotes | 60% | 5–8 |
| Pictures, shapes, text boxes, WordArt | 60% | 20–30 |
| Backstage, printing, options | 58% | 12–20 |
| Right-to-left and complex scripts | 50% | 15–25 |
| Proofing (spelling, grammar, thesaurus, languages) | 40% | 20–40 |
| Accessibility | 35% | 15–25 |
| East Asian typography | 25% | 15–25 |
| Charts, SmartArt, Draw/ink, 3D models, icons | 3% | 70–110 |
| Agent control (CLI, MCP, control channel, macros) | beyond Word | — |

Weights and evidence per area: [docs/target-app-parity.md](docs/target-app-parity.md#feature-areas).

## Languages

`crates/ui-egui/src/i18n/mod.rs` registers 91 interface choices: the English source plus 90 TSV
catalogs. One is the English UK catalog (`en-gb`); the other 89 are non-English language catalogs,
covering all 95 culture rows of `docs/readiness/languages.tsv` (some rows share a catalog). The
latest official Windows readiness result is 95/95 culture rows passing. Its language check compares
key-row presence against the union of every `*.tsv` in the i18n directory; it does not verify that
values differ from English, are accurate, or have native-speaker review. The catalogs added in
November 2026 (Arabic, Persian, Urdu, Pashto, Hebrew and the Indic languages among them) and the
earlier Igbo, Setswana, Wolof and Yoruba catalogs are AI-generated drafts that require
native-speaker review. The 19 right-to-left and Indic languages are listed in `IMPERFECT_RENDERING`:
the interface doesn't yet shape joined scripts or lay out right-to-left text, so choosing one shows
a warning first and Automatic never picks one.
See [localization-parity.md](docs/localization-parity.md) for the catalog audit.

The table lists the twelve key languages plus Thai, which is tracked separately for its proofing and font work.

| Interface language | Code | 238,736 Rust lines | cargo xtask stats, 2026-11-15 |
|---|---|---|---|
| English | en | source | 3,034 source keys |
| Simplified Chinese | zh-hans | yes | 3,034 / 77 |
| Spanish | es | yes | 3,034 / 104 |
| Hindi | hi | yes (AI draft; warns before use) | 3,034 / 46 |
| Arabic | ar | yes (AI draft; warns before use) | 3,034 / 35 |
| French | fr | yes | 3,034 / 160 |
| Portuguese | pt-br / pt-pt | yes | 3,034 each / 114 and 111 |
| Indonesian | id | yes | 3,034 / 151 |
| Japanese | ja | yes | 3,034 / 78 |
| German | de | yes | 3,034 / 149 |
| Korean | ko | yes (AI draft) | 3,034 / 38 |
| Vietnamese | vi | yes | 3,034 / 103 |
| Thai | th | yes | 3,034 keys / 92; proofing marks only certain spelling errors |

The last column is a mechanical source-value comparison, not a translation-quality measure; shared
terms and proper names may intentionally match English. No native-speaker review is recorded for a
non-English catalog. English, Polish and Thai proofing are available; other languages are not yet
proofed by Doc4Me. Word lists 30 interface languages and proofing tools for about 50. See
[localization-parity.md](docs/localization-parity.md).

## Upcoming

Ranked, to beta (detail and remaining milestones in [docs/roadmap.md](docs/roadmap.md)):

0. Raise the measured no-deferred readiness score to 100%, keeping deferred rows excluded and transparently reported: Windows run 43804632296 passes 199/220 page counts, 104/220 page-boundary checks, 216/228 dialogs (12 deferred), 276/280 shortcuts (4 deferred) and 95/95 catalog-key language checks; platforms pass 5/5. Every non-deferred check outside pagination passes. The report measures source `093eaba` and records 22 deferred rows. Prioritize pagination (it is the only dimension below 100% without deferred rows), native-speaker review of the AI-drafted catalogs, and verification of subsequent WordCraft changes against the now-accessible storytold/wordcraft snapshot `07f97737` (the table nesting limit and listed security ports have already landed)
   ([results](docs/readiness.md),
   [plan](docs/roadmap.md#path-to-100-measured-readiness)).
1. Review relevant upstream WordCraft changes before duplicating work; assess individual patches
   against this fork's remaining gaps. Open-PR counts are not maintained as current project metrics.
2. DOCX real-world corpus: 220 documents with Word's PDFs are in place and checked (all open and
   keep measured structure on save); comparing formatting and appearance with Word remains (30–50 h).
3. Preserve Word ink (`w14:contentPart`) through a round trip (2–4 h); charts, SmartArt and OLE
   objects already round-trip with all their parts.
4. Stability sweep of the open crash, hang and write-failure issues; autosave soak test (20–30 h).
5. Pagination fidelity: Word's page count on 191 of 220 corpus documents and every page's first
   and last word on 99; `w:gridBefore`/`w:gridAfter` now preserve omitted table columns in govuk-009,
   while zero-size Word frame markers remain in page flow (zenodo-030 improved from 16 to 34 pages
   but still differs from Word's 32); compat options, floating tables and
   pictures remain (30–50 h).
6. Native printing (6–10 h); dialog depth (20–30 h). Formatting revisions and content controls
   landed.


## Progress log

| Date | What landed |
|---|---|
| 2026-12-25 | WordCraft command contracts ported; password-protected OpenDocument, legacy `.doc`/`.xls` input, imposition printing, Word glossary building blocks, field-aware Compare and whole keep-with-next chains. Radio groups, OpenDocument text boxes and right-to-left text, table conversion dialogs, and wrapping around header and footer objects close the audit's open comparisons. [Audit](Doc4Me-WordCraft-parity-audit.md). |
| 2026-12-23 | WordCraft follow-up adds persistent Quick Parts, text highlighter gestures, selected columns and table operations, with expanded Fit One Page, language pack, PDF and recovery diagnostics. [Remaining comparison work](docs/gaps.md). |
| 2026-12-22 | Completed the pinned 75-entry proofing catalog, persisted Fit One Page limits in DOCX, and added DOCX import picture diagnostics to strict PDF export. [Details](docs/gaps.md). |
| 2026-12-22 | WordCraft follow-up covers canvas member editing, emphasis marks, individual SmartArt colors, Fit One Page, strict PDF diagnostics, language packs and view controls. New document-replacing commands use Doc4Me's Save Changes dialog. [Comparison and remaining gaps](docs/gaps.md). |
| 2026-12-18 | Web App: hide/show the legal footer with a saved browser preference; remove cloud-provider mentions and OAuth setup for the removed provider from web Open, policies and Pages workflow. Desktop support stays unchanged. |
| 2026-11-19 | System clipboard for objects (text boxes, pictures, shapes, icons, tables, charts, 3D models, SmartArt, equations, symbols, WordArt) across files, Doc4Me windows and other programs; fixes for stale clipboard after object copies and ribbon/menu Cut, and for Select All flattening a leading table. See `docs/readiness/system-clipboard-2026-11-19.md`. |
| 2026-11-17 | Reject failed PDF extraction rather than accepting an empty page; preserve valid blank-page comparisons. Audit five documents (52 pages), all still failing; official Windows result remains 127/219 boundaries. See extraction-order audit. |
| 2026-11-15 | Update current readiness documentation; the later publication request supersedes the earlier cancellation. Windows run 43727351543 (f01f7b6, report 4d70b3c): 93.0% overall / 94.9% without deferred, pages 190/220, boundaries 99/220; bilingual blockers match; no criteria/exclusion changes. |
| 2026-11-15 | Windows readiness run [43701689470](https://github.com/veevie55/doc4me/actions/runs/43701689470), source `fd465e8`, report commit `2a5a0b0`: 92.9% overall / 94.8% without 22 deferred; 188/220 page counts, 99/220 page boundaries, 32 and 121 failures respectively. Updated bilingual Readiness blockers and TSV to match; criteria and corpus unchanged. |
| 2026-11-14 | Table/clipboard audit: 53 commands, 32 engine regressions plus raster and UI checks; CI 6/6, 2,543 native passed; 2,552 test attributes, 237,589 Rust lines, 730 commands, ribbon 504/504. Latest measured Windows source 6127a73: 95.1% without deferred, 188/220 pages and 108/220 boundaries; table source awaits measurement. |
| 2026-11-13 | Body contextual spacing subtracts the preceding after-space from the merged gap; three regressions, CI 6/6 / native 2,508. Linux 189/220 pages, 103/220 boundaries, all five failure sets unchanged. Full box-spacing trial withdrawn after govuk-020 and zenodo-067 regressed. Windows measurement pending; latest confirmed score remains 95.1% without deferred. |
| 2026-11-13 | Windows run 43333680851 on `92025e8`, report `c098032`: 93.2% overall / 95.1% without 22 deferred. Pages 184→188/220, boundaries 102→108/220, no newly failing documents in five sets. Full CI repeated, native 2,505. Four Word-for-Mac justification trials were withdrawn after zenodo-165 regressions; no criteria or row-status changes. |
| 2026-11-13 | M14/G4 margin leading, picture spacing, header contours and Keep with next for blank paragraphs; Linux pages 184→189/220 and boundaries 97→103/220, no newly failing documents in five sets. Six new regressions, full CI 6/6 (native 2,505); Windows source da21a99 confirms the preceding break-rule arc at 94.8% without deferred; new measurement pending. |
| 2026-11-12 | Port two Word break rules from storytold/wordcraft (now accessible): period/open-parenthesis wrapping and pageBreakBefore at the mid-page top of a continuous section. CI 6/6, native 2,499; Linux corpus 184/220 pages and 97/220 boundaries unchanged, no regressions. Withdraw half-point superscript experiment after one corpus regression; upstream/reference audits preserve the fixed ruler. |
| 2026-11-12 | Tabs aligning inline pictures no longer add the text font’s descent below a pictures-only line. zenodo-156 matches 2 pages and all page boundaries; Linux corpus pages 184/220 and boundaries 97/220, no regressions. CI all six steps pass, native 2,497; Windows measurement pending. Source/reference contradiction in zenodo-023 documented without changing corpus criteria or exclusions. |
| 2026-11-12 | Contextual spacing before a same-style in-flow table (body and nested cells): govuk-034 now matches 14 pages and all boundaries; Linux corpus pages 183/220, boundaries 96/220, no regressions. CI passes 6/6 (native 2,496); Windows measurement pending. Previous Unicode fix confirmed by Windows run 43194683237, report 67d6323, at 94.6% without 22 deferred. No criteria/exclusion/deferred or Release changes. |
| 2026-11-12 | Windows run 43190908818 (`c030b15`, report `383646e`) passes 182/220 page counts and 100/220 boundaries: 94.6% without 22 deferred. Unicode sans fallback fix adds one regression; CI all 6 steps pass, native 2,494; Linux corpus unchanged with no regressions. Reference metadata audited for the 38 page-count failures; no criteria/exclusion changes and no Release. |
| 2026-11-12 | Workflow build แยก Windows ARM64, macOS, Linux, FreeBSD และ Web App รับ source ref และรันด้วยมือเท่านั้น; ปิด tag triggers เดิมทุกไฟล์; README ไทย/อังกฤษและภาพจริง 8 ภาพตรงกับ 1.1.3; actionlint และการตรวจ manual-only ผ่าน ไม่ได้สั่ง build หรือออก Release; ผู้ใช้สั่งทำงานต่อถึง readiness 100% โดยไม่นับ deferred |
| 2026-11-12 | วัตถุอิงย่อหน้าที่อยู่หน้าหรือหลังข้อความตามตัวแบ่งหน้า/คอลัมน์ก่อนจุดยึด (`govuk-001`, `zenodo-097`); เพิ่ม regression 6 ตัวและผ่านเทสต์ layout 304 ตัว อยู่ในรายละเอียดรุ่น `[1.1.4]`; CI ผ่านครบ 6 ขั้น; Linux ขอบเขตหน้า 94 → 95/220, จำนวนหน้า 181/220 เท่าเดิม; รอผล Windows ก่อนเปลี่ยนคะแนนทางการ |
| 2026-11-10 | Released Doc4Me v1.1.3. Interface catalogs for 22 more languages (all 95 culture rows now have one; AI drafts awaiting native review; RTL/Indic ones warn before use). WordCraft security port round 3, batches 9–25: import budgets (fonts, links, ODT spaces, Markdown tables), PDF link schemes, CSS/RTF font-name escaping, case-folded DOCX part names, bounded text-box and picture-alpha layout work, page parameters that saturate. Windows run 42836913553 (source `1352238`, report `8fc9173`): 92.2% / 94.1% without 22 deferred; languages 95/95, pages 174/222, boundaries 95/222. |
| 2026-11-11 | Deleted Doc4Me v1.1.3 and released it again from the latest code: nested tables capped at 18 levels, control channel and MCP refuse to discard unsaved work without `force`, undo steps share the style sheet and list definitions, AccessKit focus guard, table text no longer snapped to the document grid unless `w:adjustLineHeightInTable` is set (zenodo-103 matches Word's 29 pages), Font spacing ▲▼ arrows (0.5 pt), About window names the developer (Chatrawichai Chanprom, veevie55) instead of linking the source. Windows run 42961322752 (source `9abf2d6`, report `1df7aae`): 92.2% / 94.1% without 22 deferred; pages 175/222, boundaries 95/222. |
| 2026-11-11 | Deleted Doc4Me v1.1.3 again and released it from the latest code: theme fonts, Helvetica/Times substitution, bundled OFL metric-compatible fonts (Carlito, Caladea, Arimo, Tinos, Cousine) used after the platform's own fallbacks, mode-14 page-break mark, space before after a page break in mode < 15, page numbering from 0, continuous sections below floats, digit-hyphen line breaks, grid in tables, Font spacing ▲▼ at 0.1 pt, readiness font diagnostics. zenodo-104 and govuk-003 excluded (reference PDFs not made from their .docx), corpus 220. Windows run 43051188273 (source `bd2d2d6`, report `5292abd`): 92.7% / 94.5% without 22 deferred; pages 181/220, boundaries 99/220. |
| 2026-11-07 | Windows run 42334133340 measured `1868cb4`; report commit `ed787f9` confirms 91.3% / 93.2% without 22 deferred, page counts 174/222, boundaries 96/222 and languages 72/95, unchanged from the preceding official report. |
| 2026-11-06 | Windows readiness run 42274814600 completed on source `ed4284d`; workflow report commit `29e6672` records 91.3% / 93.2% without 22 deferred rows, pages 174/222, boundaries 96/222, languages 72/95, dialogs 216/228, shortcuts 276/280 and platforms 5/5. File open/round-trip and stability remain 222/222, performance 6/6. Pagination is one page-count and one boundary pass below the previous report; the Windows font diagnostic captured candidate substitution mappings for review. |
| 2026-11-06 | Previous official Windows readiness run 42211564189 measured source `84db9fc`; report commit `beea45d` recorded 90.5% / 93.1% without 23 deferred rows, 175/222 page counts, 97/222 boundaries, 68/95 catalog-key language checks, dialogs 210/222 and shortcuts 276/280. Run 42274814600 later superseded it. |
| 2026-11-06 | At the time, `manual.tsv` recorded Windows ARM64 `plat-002` as pass after run 42262956358 built and verified MSI and portable ZIP; run 42262955486 had been canceled before measuring this pass. The later report run 42274814600 included this status and the 22 current deferred rows. |
| 2026-11-06 | Windows run 42142329552 measured `7c8d9fb`: 90.3% total / 92.9% without 26 deferred rows; pagination 175/222 pages and 97/222 boundaries, languages 68/95, shortcuts 269/280; dialogs 208/220 with all non-deferred rows passing. `ks-329` TOC options and four machine-translated catalogs (`xh`, `zu`, `rw`, `nso`) contributed; the pagination fix corrected `govuk-005` on Linux without corpus regressions. |
| 2026-11-06 | Implemented physical keypad-minus dispatch for `ks-163`; main-row Ctrl+Alt+Minus remains Optional Hyphen and keypad Ctrl+Alt+Minus inserts Em Dash. Focused event/UI tests and all 6 `cargo xtask ci` steps pass. Windows run 42162503290 measured `abf6073`; run 42163732889 measured `d75859c`. Re-audit found legacy dialogs excluded despite the user's standing requirement to implement them; dialogs cannot be called complete until those behaviors and tests exist. |
| 2026-11-06 | Added `file.cssLinks` for `dlg-010`, mapping its `LinkStyles` behavior to the real, undoable Web Options setting serialized as `w:doNotRelyOnCSS`; external stylesheet URL lists remain unsupported. Combined keypad + CSS Links passed all 6 `cargo xtask ci` steps; run 42162503290 measured `abf6073` at 90.3% / 92.9%. One localized command label was changed to existing “Web Options” so the 64 supported catalogs remain complete. |
| 2026-11-06 | Added context-aware citation options for `ks-203` on built-in `CITATION`/`BIBLIOGRAPHY` fields; Alt+Shift+F12 then Space opens Update Field and supported citation styles, with tests for context, style action, key sequence and consuming Space. Focused tests pass 3/3 and the full 6-step `cargo xtask ci` passes. Windows run 42163732889 measured `d75859c` at 90.4% / 93.0%; following run 42172033914 measured `0ac6f2b` and shortcuts 272/280. |
| 2026-11-06 | Added `web.refresh` for `ks-177`: F9 in Web Layout updates document fields and invalidates cached layout; in Print/Draft it retains Update Field. It does not fetch external URLs because Doc4Me does not embed a browser. Engine and UI key-event tests pass; `cargo xtask ci` passes all 6 steps. Windows run 42274814600 later measured the combined source. |
| 2026-11-05 | Windows run 42025088010 measured `bb15416`: 89.8% total / 92.5% without 26 deferred rows; `dlg-041` mapped to `file.print`, dialogs 205/220. Pagination 174/222 page counts and 97/222 boundaries; languages 64/95. |
| 2026-11-05 | Windows run 42020535590 measured `041cfbc`: 89.8% total / 92.4% excluding 26 deferred rows; dialogs 204/220 after eight obsolete WordPerfect Help, Smart Tags, custom XML and legacy HTML authoring rows were excluded with reasons. Pagination 174/222 page counts and 97/222 boundaries; languages 64/95. |
| 2026-11-05 | Windows run 42017927963 measured `25cfb28`: readiness 89.3% total / 91.8% excluding 26 deferred rows, languages 64/95 after recognizing Catalan (Valencia) and Serbian Cyrillic (Bosnia & Herzegovina) as locales of complete catalogs; pagination stayed at 174/222 page counts and 97/222 page boundaries. |
| 2026-11-05 | Windows readiness run 42012615601 completed on all 222 documents: 89.2% total and 91.7% excluding 26 deferred rows; page counts 174/222, page boundaries 97/222, dialogs 204/228, languages 62/95. `de3a06e` fixed contextual spacing between paragraphs in table cells (Linux corpus 163 pages, 82 boundary checks); no release was made. |
| 2026-11-02 | Tables keep `w:trPr/w:hidden` and `w:hideMark` when saving (both were dropped, so Word showed a form's hidden rows after a Doc4Me save); a row whose end-of-row mark and content are all hidden text takes no room, and an empty end-of-cell paragraph in a `hideMark` cell doesn't count towards the row height: govuk-066 now has Word's 6 pages instead of 9. A page break ending a section's last paragraph no longer leaves a blank page, and a page-break line holding only floating objects stays at the foot of the page: zenodo-029 and zenodo-140 now have Word's page count. Linux corpus, same machine: page counts 168 → 171, page breaks 90 → 91, none worse. zenodo-023's last page differs only because its DOCX (a 2026 conversion) and its Word PDF (2022) are different versions. |
| 2026-11-02 | Released Doc4Me v1.0.0, v1.1.0 and v1.1.1 again from their own commits, then v1.1.2 (the latest), on the fork `veevie55/doc4me`: Actions of `chatraweechai/doc4me` stopped because its account is locked over billing (runs 41430786475, 41430819045, 41430823465, 41433220035; MSI and portable zip each). A page break ending the paragraph before an empty paragraph that only ends its section no longer leaves a blank page when the next section starts on a new page: zenodo-160 and zenodo-169 now have Word's page count, and on Linux the corpus moved from 166 to 168 page counts and from 89 to 90 page breaks, none worse. |
| 2026-11-01 | Mapped three classic toolbar/menu dialogs to the tested Word 365 replacement, Customize Ribbon; dialogs 187/228 and readiness 86.0% (89.2% without 26 deferred). Verified by `customize_ribbon_opens_and_the_layout_persists` and the full 222-document readiness corpus; commit `3f9b4f3`, report refreshed in `4a7e28d`. |
| 2026-11-01 | Mapped the legacy `wdDialogToolsAdvancedSettings` check to Doc4Me's tested File › Options › Advanced pane; dialogs 184/228, readiness 85.8% (88.3% without 26 deferred). |
| 2026-11-01 | Verified `eco-003` with Syncthing 2.1.7: Doc4Me created a DOCX in peer A's synced folder, opened and saved it in place on peer B, and both edits were verified after sync/reopen. Ecosystem is 5/6 (one deferred); readiness rises to 85.7% (88.2% without 26 deferred). |
| 2026-11-01 | Fixed a leading page break in a table row creating a blank page; `govuk-003` now matches the reference page count (5), while its page-boundary check remains different. Full corpus readiness remains 85.4% (87.8% without 26 deferred); page counts rise to 162/222 and page breaks remain 87/222. |
| 2026-11-01 | Added `w:gridBefore`/`w:gridAfter` row support through the DOCX model, round-trip, layout, editing and text-format conversion; govuk-009 now passes both pagination checks. Full corpus readiness rises to 85.4% (87.8% without 26 deferred), page counts to 161/222 and page breaks to 87/222. |
| 2026-11-01 | Fixed zero-size Word frame markers that grouped long runs of paragraphs into one floating frame; zenodo-030 improved from 16 to 34 pages (Word: 32) but the exact-corpus score remains 160/222 page counts and 86/222 page-break checks. Excluded dlg-040 because its published definition is Macintosh-only, changing dialogs from 183/229 to 183/228 and readiness from 85.2% to 85.3% (87.7% without 26 deferred). Syncthing 2.1.7 peers connected, but their cluster config was rejected; eco-003 remains untested. |
| 2026-11-01 | Full readiness re-measured on all 222 verified corpus documents: 73.4% stale report → 85.1% fresh baseline → 85.2% after the Outline shortcut, DOCX nested-image text-box fix and Alt+Shift+F10 actions menu. Shortcuts 268/280; DOCX round-trip 222/222. Stability and performance 100%; remaining main gaps are pagination (55.4%), dialogs (90.0% Features), localization (30/95). |
| 2026-10-25 | View › Window works (New Window, Split, Arrange All, View Side by Side, Synchronous Scrolling, Switch Windows); Insert › Screenshot › Screen Clipping through the system's own clipping (Snipping Tool, `screencapture`, the XDG Screenshot portal or a desktop tool), inserted as one undoable picture; Insert › Online Video (a poster picture keeping `wp15:webVideoPr`, played in the browser) and Insert › 3D Models (`.glb`, `.stl`, `.obj` drawn as a picture); the web build passes clippy on wasm32; then Online Pictures (Openverse), Translate (MyMemory or LibreTranslate), Get Add-ins (Doc4Me's own catalog), Ink Equation and Ink to Math (own recogniser) and Dictate (whisper.cpp on the computer); catalog 499/499 |
| 2026-10-24 | Home › Font: Convert to Thai Digits and Convert to Arabic Digits (0–9 ↔ ๐–๙ in the selection, each run keeping its formatting, a revision with Track Changes on); dates and times people see (Insert › Date and Time, DATE fields, the date picker's today, the Home greeting) use the computer's time zone instead of UTC; Save As and File › Export write page images as JPG/JPEG (`file.exportJpeg`) as well as PNG; CI passes the signing secrets to the packaging step only |
| 2026-10-22 | Doc4Me 1.1.1: Distributed and Thai Distributed alignment buttons; character spacing Normal/Expanded/Condensed by 0–1584 pt; releases can be made from the Actions tab (`release: true`) |
| 2026-10-21 | Doc4Me 1.1.0: the Thai and Word-fidelity work since 1.0.0 as a Windows x64 MSI and portable zip (installs over 1.0.0); reading-mode and status strings filled in the ru/hu/tr/th/it catalogs (th: 2,452 entries); equation normal text (`m:nor`) in TH Sarabun sized like the original, with a test |
| 2026-10-19 | Thai interface (`th`, 2,433 entries, complete); Thai misspelling list 105 pairs; review fixes: Arabic ligatures kept, substituted fonts keep the requested font's line spacing (Cambria, Courier New, Thai fonts drawn with Sarabun), Thai numbering switches a decimal list, Thai/Latin words spelled apart |
| 2026-10-16 | Thai and Word fidelity: single line spacing from Word for Windows' font metrics (Sarabun 1.853 em, as Word for Windows paginates it); kerning only with `w:kern` and ligatures only with `w14:ligatures` (read and saved), as Word does; TH Sarabun New / PSK / IT๙ drawn with Sarabun at their own letter height, advance widths, kerning and line spacing when not installed; Thai counting list numbers (หนึ่ง … สิบเอ็ด … หนึ่งร้อยเอ็ด) and Thai list kinds in the Numbering menu; Thai proofing (typing-order mistakes, common misspellings with Royal Society spellings) |
| 2026-10-15 | Doc4Me 1.0.0 review fixes: Thai digits, ฿ and Thai/Khmer punctuation never start a line; Thai letters number ก ข ค ง (no ฆ); Thai Distributed lines end at the margin when they wrap after a space; built-in styles no longer pin complex-script sizes (a 36 pt run shows its Thai at 36 pt) and .docx export spells them out for Word; interface text boxes keep raised Thai tone marks; theme fonts no longer give body styles the heading face; the Layout tab no longer trips an egui assertion in debug builds; Navigation headings left-aligned again; installers carry NOTICE, the font licences (OFL) and the Unicode licence; .docx canvases saved by WordCraft keep their turn |
| 2026-10-14 | Doc4Me 1.0.0: renamed from WordCraft (crates, binaries, installer with its own MSI UpgradeCode, app id `io.github.chatraweechai.doc4me`; ArtCraft brand files removed as the brand terms require); Sarabun (OFL) bundled as the default document and interface font; Thai, Lao and Khmer wrap between dictionary words (ICU4X) and double-click, Ctrl+arrows and the word count use them; Thai tone marks stay inside words; Thai list numbers (๑, ก); new documents carry complex-script font/size/bold for Word; Windows x64 installer built by GitHub Actions |
| 2026-10-11 | Hide White Space (#645): `view.hideWhiteSpace` (View › Show checkbox, or double-click the gap between pages) collapses margins, headers and footers between pages to a thin line in Print Layout; screen only, page count unchanged |
| 2026-10-11 | Fonts: Palatino Linotype and Book Antiqua fall back to Palatino (macOS) or TeX Gyre Pagella / P052 / URW Palladio (Linux) before generic serif (#670) |
| 2026-10-11 | Turkish (`tr`) interface completed (#774): 2,325 entries, every key of the Russian catalog (equation gallery, built-in style names, watermarks, paper sizes, preview tiles); the interface audit checks Turkish too |
| 2026-10-12 | Navigation headings truncate within the resizable pane, with an ellipsis for long titles and full text on hover (#759) |
| 2026-10-11 | Reading Mode: existing View ribbon button now opens a read-only, viewport-column layout with animated horizontal paging, transient display controls, heading navigation (Navigation pane) and resize anchoring; document layout and export unchanged |
| 2026-10-11 | DOCX open/save keeps inherited complex-script size, bold and italic independent of Latin formatting; explicit values are retained, and font commands still format both scripts. Covered by synthetic round trips and a local GUI save/reopen check. |
| 2026-10-11 | Czech (`cs`) interface catalog: 2,021 entries (the full zh-hans key set), Czech locale detection and persisted language choice |
| 2026-10-11 | Polish: interface (`pl`, the thirteenth language, every catalog key) and proofing — spelling against the installed Hunspell `pl_PL` dictionary (read at runtime, not bundled) through a new Hunspell-style affix engine, suggestions tuned for Polish, Polish grammar rules with Polish messages, TeX Polish hyphenation patterns (MIT option); proofing language per run (`w:lang`) for squiggles, F7, suggestions and hyphenation, languages without tools left unmarked; Review › Language menu and the status bar's language; a Polish interface writes new documents in Polish |
| 2026-10-11 | German (`de`) interface (#574): 2,021 translated entries covering the full zh-hans key set, locale and saved-preference tests, bundled-font checks; no German proofing resources |
| 2026-10-11 | `.doc` import keeps pictures and drawings (#551): inline and floating pictures (PNG, JPEG, DIB, EMF, WMF), shapes, lines, groups and text boxes with position and wrap, from [MS-ODRAW] |
| 2026-10-11 | Tables resize with the mouse (#217): drag a column border (the neighbour makes up the difference; Shift moves one column), a row's bottom border, or the handle past the bottom-right corner to scale the table; a dashed guide while dragging, one undo step per drag; `table.resizeDrag` for agents |
| 2026-10-11 | Animation effects setting: File › Options › Accessibility › Animation effects (Use system setting, On, Off). With the system's animations off (Windows' Animation effects, macOS' Reduce motion, the Linux/BSD desktop's setting, a browser's reduced motion) the page no longer smooth-scrolls: wheel notches and Ctrl+wheel zoom land at once, in the document and in every list and pane, and menus and buttons don't fade; `ui.animations` for agents |
| 2026-10-11 | Linux/BSD: Open, Save As, Export and Insert Picture work without a file chooser portal or zenity (labwc, sway…): Doc4Me shows its own file browser and says how to get the system dialog; File › Open › Browse in Doc4Me… is always there (#576) |
| 2026-10-11 | Every measurement follows File › Options › Advanced › Measurement units (#755): the Line Numbers "From text" distance and the Hyphenation zone, still fixed in inches after #485, now convert like every other dialog |
| 2026-10-11 | Review › Track Changes Options › Show revisions in balloons: tracked deletions in the body leave the text for "Deleted: …" balloons in the margin, joined to where they were (the option was saved but drew nothing new before) |
| 2026-10-11 | Security review fixes: `ui.render`/`ui.screenshot` without a `path` (and the MCP bridge's `render_page`/`screenshot`) return the PNG in the reply instead of writing a fixed name into the shared temporary folder; exported HTML/Markdown write `href` only for web, mail, bookmark and relative links, never `javascript:` and other schemes (one allow-list in `doc4me_doc::link`) |
| 2026-10-11 | Design tab: the style set gallery gets a box and gaps of its own, so it no longer runs into Colors and Fonts (#638) |
| 2026-10-11 | File › Print: page preview, page range (all, current, selected, custom 1-3,5), odd/even, copies and collate go into the printed PDF (`file.printPdf`, `ui.print` params); printer, duplex and pages per sheet are still the system dialog's (#641, stage 1) |
| 2026-10-11 | A vertically merged table cell (eraser on a horizontal border) lays out, shows and clicks as one cell spanning its rows (#640) |
| 2026-10-11 | Word XML files (#548): Word XML Document (Flat OPC `.xml`) opens and saves through the DOCX reader and writer; Word 2003 XML opens (styles, lists, tables, sections, notes, comments, pictures, hyperlinks) |
| 2026-10-11 | Font fallback indexes which characters each installed font maps, reading each font file once (#605): text in a script no installed font covers no longer re-reads every system font per distinct character (200 such characters: 13 s → 0.2 s) |
| 2026-10-11 | Find and Replace special characters (`^p`, `^t`, `^#`, `^&` …) and Use wildcards (ranges, counts, word anchors, groups with `\1` in Replace); `^p` finds and splits paragraphs; Special ▾ menu and search options in the dialog (#543) |
| 2026-10-11 | Typing parity (#546): `+---+` Enter makes a table, `> ` `-> ` `=> ` arrow bullets, smileys inside words (`ok:)`), Undo right after a border line brings the characters back |
| 2026-10-11 | Windows: DirectX 12 shaders compile with FXC, built into Windows, so the app no longer quits at launch with "Parent device is lost" when no matching `dxcompiler.dll` + `dxil.dll` pair is around (#603) |
| 2026-10-11 | Insert › SmartArt (#497): list, process, cycle, hierarchy, pyramid, radial, matrix and Venn graphics laid out by our own code, Text Pane, SmartArt Design tab (Add Shape, Promote, Demote, layouts, colours, Reset); saved as DOCX diagram parts with the drawing. Catalog 410/441 (93.0%) |
| 2026-10-11 | Outline view (#493): Outlining tab, outline symbols and indents, collapse/expand, Show Level, first line only, plain text; catalog 428/450 → 441/463 (95.2%) |
| 2026-10-11 | Vertical sections (#491): Layout › Text Direction turns the section (or the cell or text box the caret is in); lines run top to bottom, right to left, ideographs upright; `w:textDirection` in `w:sectPr` read and written |
| 2026-10-11 | File › Options in Word's panes (#485): General, Display, Proofing, Save, Language, Accessibility, Advanced, Agents; initials, individual formatting marks, spelling ignore options, custom dictionary, overtype, typing replaces selection, measurement units, recent-documents count, print options; `file.options` reads and sets them headlessly |
| 2026-10-11 | Right-click Wrap Text submenu on pictures, shapes and text boxes: wrapping styles, Move with Text / Fix Position on Page (#513) |
| 2026-10-11 | Caret animation: keys and typing glide the caret to its new place in 100 ms along the curve measured from Word for Windows, and the blink fades; clicks and scripted moves don't glide. File › Options › Advanced › Animation turns it off, kept between runs; `ui.caretAnimation` for agents |
| 2026-10-11 | Paragraph dialog options (#512): mirror indents (`w:mirrorIndents`, laid out on even pages), same-style spacing, suppress line numbers, don't hyphenate |
| 2026-10-11 | Screen readers can read the document canvas (#488): paragraphs, headings, lists, tables, links, pictures and the caret exposed through AccessKit |
| 2026-10-11 | Add fonts without rebuilding (#582): Home › Font › Add Font… (end of the font list), dropping a TTF/OTF/TTC/WOFF/WOFF2 file, or `font.add`/`font.list`/`font.remove` for agents. Files are checked (50 MB cap, every face must parse and map characters), never replace a bundled or loaded face, and are kept between runs (desktop: `fonts` in the settings folder; web: IndexedDB). Linking a font by URL is still to come |
| 2026-10-11 | Print Markup (#589): File › Print/Export checkbox, `file.printMarkup`, `markup` on save/export commands and `doc4me-cli convert --markup` print comments (with replies) in balloons beside each page, scaled to the paper like Word's "Document showing markup"; HTML, Markdown and text copies end with the comments |
| 2026-10-11 | Custom colours (#606): every colour drop-down gains Recent Colors and More Colors…, which opens a Colors dialog with a Standard honeycomb and a Custom hue/saturation field, lightness slider, RGB/HSL numbers and a hex box |
| 2026-10-11 | Complex scripts (#604): Myanmar, Khmer and Indic text shaped one script at a time in OpenType fallback fonts (regular weight, not AAT-only fonts), the caret and line breaks never split a syllable, Myanmar wraps between syllables, Backspace removes one sign at a time |
| 2026-10-11 | Any text file opens (#569): `.m3u`/`.m3u8` playlists and other unknown extensions open as plain text with encoding detection (UTF-8, BOMs, UTF-16, Windows-1252), misnamed Word/RTF files by their signature; binary files give a clear error |
| 2026-10-11 | Select by dragging whole units (#549): after a double-click the drag grows by words, after a triple-click by paragraphs, after Ctrl+click by sentences, as in Word |
| 2026-10-11 | Compare / Combine dialog with comparison settings, Restrict Editing pane (exceptions, SHA-512 password, locked styles; DOCX round trip), AutoCorrect Options dialog saved per user (#412) |
| 2026-10-11 | DOCX diagrams (#611): lines, connectors and boxes styled by the theme now show (they were invisible); callouts and flowchart boxes drawn as the nearest shape; VML lines, rectangles and ovals |
| 2026-10-11 | WordArt (#416): text fill/outline/shadow/glow/reflection, Transform warps, our own styles; straight/elbow/curved connectors glued to shapes that re-route; DOCX round trip |
| 2026-10-11 | Content controls (`w:sdt`) kept, shown and edited; Developer tab, Design Mode, Properties dialog (#381) |
| 2026-10-11 | Insert › Chart (#409): column, bar, line, area, pie, doughnut and scatter charts with Chart Design (type, Edit Data, title, legend, data labels), saved as real chart parts; catalog 408/439 (92.9%) |
| 2026-10-11 | Line Numbers, Hyphenation (zone, CAPS, consecutive limit, Manual), Language, Envelopes and Labels dialogs (#407); hyphenation options kept in DOCX; 30 modal dialogs |
| 2026-10-11 | Accessibility (#386): Alt Text pane for every object and table, Mark as decorative, alt text round-trips in DOCX, deeper checker with fix actions |
| 2026-10-11 | References dialogs (#402): Caption (labels, chapter numbering), Index and Mark Entry, Custom Table of Contents, Source Manager and Create/Edit Source, with TOC/INDEX/XE/SEQ switches honoured on update |
| 2026-10-11 | Font dialog: separate Asian text font and Latin text font (#505); `format.font {"eastAsia"}`; East Asian fonts found by the font scan (OS/2 code pages) |
| 2026-10-11 | Document grid (#391): Page Setup › Document Grid sets lines per page and characters per line (`w:docGrid` round trip); lines snap to the line pitch, East Asian characters to the character pitch; View › Gridlines shows it |
| 2026-10-11 | Move tracking (#400): `w:moveFrom`/`w:moveTo` and their named ranges kept in DOCX, a tracked cut and paste of a paragraph or sentence records a move, accept/reject at either end resolves both, green double strikethrough/underline and "Moved from/to" balloons |
| 2026-10-11 | Footnote and Endnote dialog from the References › Footnotes launcher: options per section or document (below text, end of section, number format, start at, restart each section or page), custom marks, convert footnotes ↔ endnotes; kept in DOCX (#385) |
| 2026-10-11 | Shape Format › Text: text direction, Align Text and linked text boxes (Create Link / Break Link), read and written in DOCX (#369) |
| 2026-10-11 | Quick Access Toolbar KeyTips in the customized button order (Alt/F10 then a number), disabled-command checks and a saved File › Options switch (`ui.keytips`), #620 |
| 2026-10-11 | Mail-merge recipients from Excel (.xlsx/.xlsm) and OpenDocument (.ods) spreadsheets, with Select Table to pick the sheet (#334) |
| 2026-10-11 | Insert › Icons (#309): a library of 61 original icons drawn in code, a searchable picker and Icon Color |
| 2026-10-11 | Home › Font › Enclose Characters (#297): circle, square, triangle or diamond around a character, saved as Word's `EQ \o\ac` field |
| 2026-10-11 | Phonetic Guide (#288): ruby text over base text, `w:ruby` round trip |
| 2026-10-12 | Custom XML backing stores preserved as opaque data and related properties through edited DOCX saves; content-control markup is handled by the existing reader/writer and #532 bibliography I/O remains separate; binding evaluation and readiness unchanged |
| 2026-10-12 | Imported TOCs keep actual result boundaries, nested page fields, formatting and locks through DOCX saves without relying on TOC styles; existing engine-managed styled TOCs remain refreshable |
| 2026-10-11 | Customize Ribbon and the Quick Access Toolbar: custom tabs and groups, hide and reorder tabs, add or remove toolbar commands (right-click any button, or the toolbar's … menu); kept between runs (#379, #376) |
| 2026-10-11 | Customize Keyboard: assign, remove and reset keyboard shortcuts; custom keys override built-ins and are kept between runs (#368) |
| 2026-10-12 | Native saves use exclusively created sibling temporary files, synchronize before replacement and clean up on failure; existing temporary-name files/links and original files on failed saves are protected. Synthetic CLI and focused tests on macOS; no new Word parity or readiness claim. |
| 2026-10-11 | Field codes like Word's field keys (#339): show codes (Alt+F9, Shift+F9), edit, unlink, lock and step through fields |
| 2026-10-11 | Word's common keyboard shortcuts (#330): 101 → 125 of ~250 |
| 2026-10-11 | Hungarian (`hu`) interface: all 2,419 catalog entries, built-in style names translated, `hu-HU` system locales and a saved language choice; locale, catalog and bundled-font tests; no Hungarian proofing resources |
| 2026-10-11 | Turkish (`tr`) interface: all 1,307 catalog entries, `tr-TR`/`tr-CY` system locales and a saved language choice; command search keeps Turkish dotted and dotless I apart (`italik` finds İtalik); locale, catalog, search and bundled-font tests; no Turkish proofing resources |
| 2026-10-11 | Italian (`it`) interface (#594): 2,399 entries, feature names as Italian Word users know them, locale and saved-preference tests, bundled-font checks; no Italian proofing resources |
| 2026-10-11 | Citations and bibliography in all 12 of Word's styles: Harvard, ISO 690 (author-date and numerical), Turabian, GB/T 7714, GOST (name and title sort) and SIST02 join APA, MLA, Chicago and IEEE; numbered styles count in order of first citation (#383) |
| 2026-10-11 | Interface size setting (#475): File › Options › General scales the interface 80–200 % on top of the system display scale, kept between runs; `ui.interfaceSize` for agents |
| 2026-10-11 | DOCX paragraph defaults: preserve omission separately from explicit empty defaults, with repeated-save and default-edit regressions |
| 2026-10-11 | Formatting revisions (#41): `w:rPrChange`/`w:pPrChange`, table/row/cell, section and numbering changes kept in DOCX; formatting recorded as revisions while tracking; accept/reject, Reviewing Pane descriptions, "Formatted: …" balloons and change bars |
| 2026-10-11 | Draw: Lasso Select (move, recolour, delete the strokes inside a loop), Add Pen gallery kept between runs, Ink to Shape (own recogniser: line, rectangle/square, ellipse/circle, triangle, polygon), Ink Replay in drawing order with play/pause/rewind/forward; drawing order kept in DOCX (#395); catalog 406/434 (93.5%) |
| 2026-10-10 | Estonian (`et`) interface (#294): 1,161 translated entries, locale and saved-preference tests, bundled-font checks; no Estonian proofing resources |
| 2026-10-10 | Draw tab: pen, pencil and highlighter ink, stroke eraser, Select, Review › Hide Ink; ink saved to DOCX as DrawingML freeforms (#307); catalog 399/431 (92.6%) |
| 2026-10-10 | Draw Table and Eraser (#303): a pen draws one-cell tables and splits cells along drawn lines; the eraser merges the cells beside a border. Catalog 393/431 (91.2%) |
| 2026-10-10 | DOCX charts, SmartArt and OLE objects survive open and save with their parts (#319) |
| 2026-10-10 | Full re-measure against Word for Mac 16.113.4 and progress docs to the craftrules standard (this page, `docs/target-app-parity.md`, `gaps.md`, `roadmap.md`, `architecture.md`, format/layout/UI/hardware/localization parity; `docs/parity.md` → `docs/parity-checklist.md`). Landed the same day (~80 PRs): equations with OMML and an Equation tab (#191); Word 97-2003 `.doc` import (#145); right-to-left and Persian text (#207); Zotero integration (#189); Read Aloud player (#190); text boxes and floating objects editable (#46) and placed like Word (#136); floating tables (#137); track-changes fixes (#125, #244); typing parity with Word (#204); hidden text (#173); save prompts and AutoSave rules (#151); LaTeX import/export (#11); keytips and mini-toolbar (#43); Spanish, Ukrainian and Brazilian Portuguese interfaces; system theme (#249); Linux file dialogs no longer freeze (#246); Chinese UI font on Windows (#248); every installed font weight (#239); cell text direction (#245); Paste Special (#235), Advanced Find (#234), Column Selection (#237), Style Inspector (#236), custom table styles (#256), View gridlines (#243), zoom buttons (#232), inertial touchpad scrolling (#252), File Info fields kept (#268), ¶ in mixed-direction paragraphs (#278), Serbian interface (#250), table Height/Width boxes, AutoFit Contents and Table Properties (#44), AutoSave switch greyed out with the reason where it can't save (.md/.txt/.html, unsaved, browser) (#196, #176), OpenGL fallback on Windows PCs without a DirectX 12 driver (#316), Columns, Symbol and Field dialogs (#321), Tabs and Borders and Shading dialogs (#320); free rotation and flips for pictures, shapes and text boxes with a rotation handle (#332); v0.4.0 released; file associations on Windows and Linux with a Make-default button in Options (#295) |
| 2026-10-09 | Interface languages follow the system or Options (#12; zh-hans, zh-hant, ja); TOC page numbers as an updatable field (#52); rotating log file (#17); window geometry remembered (#38) |
| 2026-10-08 | v0.2.0 and v0.3.0 released; Flatpak and AppImage auto-update (#22) |
| 2026-10-07 | v0.1.0 released; contributor credits in About (#6) |
| 2026-10-06 | Layout arc: wrap around floats, text boxes, page borders, line numbers, row splitting, drop caps, hyphenation, comment balloons; release pipeline for every platform; first estimate (~62% real feature parity, 120–150 h to 100%) |
| 2026-10-05 | M0–M12 first versions: model, layout, render, engine with 200+ commands, Word-style UI, DOCX I/O, PDF and other formats, references, review, mailings, CLI, MCP, web |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-23 | minor | Recorded the command and document-format follow-up and remaining WordCraft comparison. |
| 2026-12-22 | minor | Recorded the full proofing catalog and DOCX persistence and export diagnostics. |
| 2026-12-22 | minor | Recorded the WordCraft feature follow-up and the remaining differences. |
| 2026-12-18 | minor | Web App can hide/show its legal footer and remembers the choice; the web Open page and GitHub Pages content no longer mention the removed cloud provider. Desktop support remains. |
| 2026-12-18 | minor | Added persistent 3/2/1-row Ribbon layouts and an action to restore the full layout. |
| 2026-12-17 | minor | Copy/Cut transfers multiple unique selected objects; rich clipboard shortcut regressions cover shape and text box formatting. |
| 2026-11-25 | minor | Added a manual Release option to sign Windows and macOS packages using a protected signing environment. |
| 2026-11-18 | minor | Count the final empty paragraph in populated legacy table cells even with hideMark. govuk-045 passes all 23 boundaries in the isolated Linux comparison. |
| 2026-11-18 | minor | Nested-table final mark, Verdana advance fitting and source-aware PDF ActualText: Linux govuk-017/zenodo-027 newly pass, 128→130/219 boundaries, counts unchanged. Partial losses and reader interoperability are documented; Windows run 44224006895 confirms 129/219 boundaries and 219/219 page counts. |
| 2026-11-18 | minor | Ignore the manual break’s font metrics after text; retain blank-line formatting. Regression coverage for typing, body/table layout and compatibility 14/15. Corpus results unchanged; see manual-break audit. |
| 2026-11-17 | minor | Initial table header/body prefix and caption: govuk-052 now matches all boundaries, Linux 119→120/219, all counts unchanged; partial changes in failing zenodo-108/173 documented. CI 6/6; Windows pending. |
| 2026-11-17 | minor | Floating text-box AutoFit restores govuk-002 page 24; Linux boundaries 118→119/219, page counts unchanged, no regression. Windows confirmation pending; 100 corpus-breaks failures remain. |
| 2026-11-16 | minor | Windows run 43804632296, engine 093eaba, report 15584f5: 199/220 page counts (zenodo-067 and zenodo-115 newly match after the Overpass line and Garamond metrics), 104/220 boundaries, 93.4% overall / 95.3% without deferred; no newly failing row versus report 3fca7cd. Criteria, corpus, exclusions and deferred unchanged. |
| 2026-11-16 | minor | Windows runs 43794297193 (engine 02a6aa9: 195/220 pages, govuk-068 and zenodo-091 newly match) and 43796305956 (engine df4f160, report 3fca7cd: 197/220 pages, 103/220 boundaries, zenodo-156 and govuk-043 newly match), 93.3% overall / 95.2% without deferred; no newly failing row in either. Criteria, corpus, exclusions and deferred unchanged. |
| 2026-11-16 | minor | Windows run 43792165925, engine 6d4976c, report 5f362a3: 193/220 page counts (zenodo-082 newly matches after the Cambria Math line fix), 102/220 boundaries (zenodo-032/073/082 newly match), 93.2% overall / 95.1% without deferred; no newly failing row versus report 7e50321. Criteria, corpus, exclusions and deferred unchanged. |
| 2026-11-16 | minor | Windows run 43785505707, engine 55d0c37, report 7e50321: 192/220 page counts (govuk-036 newly matches after the restart-recto fix), 99/220 boundaries, 93.0% overall / 94.9% without deferred; no newly failing row versus report b6e1076. Criteria, corpus, exclusions and deferred unchanged. |
| 2026-11-16 | minor | Windows run 43776538181, engine e00daf1, report b6e1076: 191/220 page counts, 99/220 boundaries, 93.0% overall / 94.9% without deferred; zenodo-136 newly matches, no newly failing corpus row. Prepare v1.1.4 refresh with unchanged criteria. |
| 2026-11-14 | minor | Table/clipboard and popup layering verified; CI 6/6, 2,543 native passed; Windows run 43541894863, source 97e1d6f, report 7a38383: 95.1% without 22 deferred; pages 188/220, boundaries 108/220. Target 100% remains open. |
| 2026-11-14 | minor | Table/clipboard audit: 53 commands, 32 engine regressions plus raster and UI checks; CI 6/6, 2,543 native passed; 2,552 test attributes, 237,580 Rust lines, 730 commands, ribbon 504/504. Latest measured Windows source 6127a73: 95.1% without deferred, 188/220 pages and 108/220 boundaries; table source awaits measurement. |
| 2026-11-13 | minor | Body contextual spacing follows ECMA-376 17.3.1.9: max(10,12)−10 leaves 2 pt, with additive-spacing and four-paragraph controls. Three regressions; CI 6/6, native 2,508; Linux corpus unchanged in all five sets. Full box-spacing trial withdrawn after govuk-020/zenodo-067 regressions; latest Windows source `92025e8` is still 95.1% without deferred pending a new measurement. |
| 2026-11-13 | minor | Windows run 43333680851 measured margin-leading/picture/header/blank-line Keep with next source `92025e8` (report `c098032`): 95.1% without deferred; pages 184→188/220, boundaries 102→108/220, no newly failing document in five sets. Recheck full CI (2,505 native); withdraw all four Mac justification experiments after zenodo-165 regressed; retain fixed criteria and document the mirrored-restart/Arabic-fallback investigation. |
| 2026-11-13 | minor | M14/G4 margin leading: allow trailing multiple-spacing leading in the page margin; font-leading for pictures outside cells and grids; header contours wrap body starts and clear full-width continuations; Keep with next fits a final plain blank mark. Six new regressions, CI 6/6 / native 2,505; Linux pages 184→189/220, boundaries 97→103/220, no newly failing documents. Latest source awaits Windows measurement; criteria and deferred/excluded unchanged. |
| 2026-11-12 | minor | Port full-stop/open-parenthesis line breaking and pageBreakBefore at a continuous section’s top mid-page from accessible storytold/wordcraft. Two regressions; CI all 6 steps pass, native 2,499; Linux corpus unchanged with no regressions. Superscript half-point rounding was withdrawn after zenodo-093 regressed; no criteria or excluded/deferred changes. |
| 2026-11-12 | minor | Alignment tabs do not add text descent to a pictures-only line, matching the existing image-only baseline rule. zenodo-156 now matches 2 pages and all boundaries; Linux corpus pages 183→184/220, boundaries 96→97/220, no regressions. One new regression retains descent for actual text; CI all six steps pass, native 2,497. Windows remeasurement pending; fixed criteria/excluded/deferred unchanged. |
| 2026-11-12 | minor | Suppress contextual space after a paragraph before an in-flow table starting with the same paragraph style, including nested tables. Linux govuk-034 now matches 14 pages and all boundaries: corpus pages 182→183/220, boundaries 95→96/220, no regressions; two new regressions, CI all six steps pass (2,496 native tests). Windows run 43194683237 confirmed the earlier Unicode fix (94.6% without 22 deferred); table-spacing change awaits Windows measurement. |
| 2026-11-12 | minor | Windows run 43190908818 measured `c030b15`, report `383646e`: 92.7% / 94.6% without 22 deferred, pages 182/220 and boundaries 100/220. Fix Unicode sans names selecting monospace; CI all 6 steps passed (2,494 native tests); Linux 220-document results unchanged. Audit reference metadata without changing criteria or excluded/deferred rows. Font change awaits Windows measurement. |
| 2026-11-12 | minor | Preserve floating drawing stacking order across DOCX/JSON, paint and Arrange commands; handle standalone breaks before empty continuous-section ends; readiness criteria and excluded/deferred rows unchanged; new Windows measurement pending |
| 2026-11-12 | minor | แก้วัตถุที่อิงตำแหน่งย่อหน้าและอยู่หน้าหรือหลังข้อความให้ตามตัวแบ่งหน้า/คอลัมน์ก่อนจุดยึด; ผล Windows ล่าสุดยังเป็น run 43051188273 (92.7% / 94.5% ไม่นับ 22 deferred), รอวัดโค้ดรอบนี้ |
| 2026-11-10 | minor | Headline, By dimension, Languages, Upcoming, Releases and progress log brought up to run 42836913553 (92.2% / 94.1%, languages 95/95) and release v1.1.3 |
| 2026-11-11 | minor | Headline numbers, Releases and progress log brought up to run 42961322752 (92.2% / 94.1%, pages 175/222) and the re-released v1.1.3 |
| 2026-11-11 | minor | Headline numbers, stats (2,487 tests, 233,735 lines) and progress log brought up to run 43051188273 (92.7% / 94.5%, pages 181/220, boundaries 99/220, corpus 220 after two exclusions) and the re-released v1.1.3 |
| 2026-11-02 | minor | Progress log and Change line: hidden table rows and `hideMark` (govuk-066), page break ending a section's last paragraph (zenodo-029, zenodo-140); Linux page counts 171/222, page breaks 91/222 |
| 2026-11-02 | minor | Releases row and progress log: v1.0.0–v1.1.2 released on the fork `veevie55/doc4me` (v1.1.2 the latest); Change line: a page break before an empty paragraph ending a section leaves no blank page (Linux: page counts 168/222, page breaks 90/222) |
| 2026-10-25 | trivial | Measured readiness 66.1% → 73.4% (stage C: Word's default shortcuts, 23 more Word dialogs, every interface string in all 18 languages, Linux and web builds checked, paragraph spacing, page-break marks and picture lines like Word) |
| 2026-10-27 | trivial | Readiness target raised from 95% to 100% measured (owner) |
| 2026-10-25 | trivial | Readiness target raised from 80% to 95% measured (owner) |
| 2026-10-25 | minor | First measured readiness, 66.1% (`cargo xtask readiness`, 222 real-world documents), replaces the ~60% estimate; Measured column by dimension; stage line, why not beta and Upcoming 0, 2 and 5 from the results |
| 2026-10-25 | trivial | Why not beta and Upcoming: Aptos drawn with the bundled Intos; Ecosystem and AI rows: Microsoft's systems and the in-app AI provider out of scope; Upcoming 0: measured readiness to 80%; Upcoming 1 keeps following WordCraft |
| 2026-10-25 | trivial | Progress log: View windows, Screenshot, Online Video, 3D Models and the remaining catalog items (499/499); counts re-measured (625 commands, 1,816 tests); Upcoming #1 names this repository's open PRs |
| 2026-10-24 | trivial | Progress log: Doc4Me 1.1.1 and the Thai digit conversion; Releases row; target is Word for Windows; counts and stale gaps corrected |
| 2026-10-21 | trivial | Progress log: Doc4Me 1.1.0; Releases row; the progress-log table's two 2026-10-11 rows moved below its delimiter row, so the table renders |
| 2026-10-19 | trivial | Progress log and Languages: Thai interface catalog |
| 2026-10-16 | trivial | Progress log: Thai proofing, Thai counting, TH Sarabun metrics, Word for Windows line spacing; Languages proofing line |
| 2026-10-14 | trivial | Progress log: Doc4Me 1.0.0 (rename, Sarabun, Thai word breaks); Releases row |
| 2026-10-11 | trivial | Progress log and shipped languages: Turkish interface completed, 2,325 entries (#774) |
| 2026-10-12 | trivial | Progress log: Navigation heading truncation (#759) |
| 2026-10-11 | trivial | Progress log: Reading Mode implementation |
| 2026-10-11 | trivial | DOCX complex-script formatting inheritance fix and round-trip coverage |
| 2026-10-11 | minor | Czech (`cs`) interface catalog added |
| 2026-10-11 | trivial | Progress log: German interface (#574) |
| 2026-10-11 | trivial | Progress log: tables resize with the mouse (#217) |
| 2026-10-11 | trivial | Progress log: Animation effects setting |
| 2026-10-11 | trivial | Progress log: built-in file browser when the system file dialog is unavailable (#576) |
| 2026-10-11 | trivial | Progress log: security review fixes (temp files, exported link schemes) |
| 2026-10-11 | trivial | Progress log: Find and Replace special characters and wildcards (#543) |
| 2026-10-11 | trivial | Progress log: Windows DX12 shaders compiled with FXC (#603) |
| 2026-10-11 | trivial | Progress log: Insert › SmartArt (#497); catalog 429/451 → 437/458 (95.4%) |
| 2026-10-11 | trivial | Progress log: Outline view (#493) |
| 2026-10-11 | trivial | Progress log: vertical sections (#491) |
| 2026-10-11 | trivial | Progress log: Paragraph dialog options, mirror indents (#512) |
| 2026-10-11 | trivial | Progress log: Print Markup (#589) |
| 2026-10-11 | trivial | Progress log: custom colours via More Colors… (#606) |
| 2026-10-11 | trivial | Progress log: complex-script shaping (#604) |
| 2026-10-11 | trivial | Progress log: unknown text extensions open as text (#569) |
| 2026-10-11 | trivial | Progress log: drag-select by words/paragraphs/sentences (#549) |
| 2026-10-11 | trivial | Progress log: content controls (#381) |
| 2026-10-11 | trivial | Progress log: Insert › Chart (#409); catalog 408/439 (92.9%) |
| 2026-10-11 | trivial | Progress log: Line Numbers, Hyphenation, Language, Envelopes and Labels dialogs (#407) |
| 2026-10-11 | trivial | Progress log: Alt Text pane, decorative objects, deeper accessibility checker (#386) |
| 2026-10-11 | trivial | Progress log: Draw lasso, Add Pen, Ink to Shape, Ink Replay (#395); catalog 406/434 |
| 2026-10-11 | trivial | Progress log: document grid (#391) |
| 2026-10-11 | trivial | Progress log: text direction, Align Text and linked text boxes (#369) |
| 2026-10-10 | trivial | Progress: Drawing Canvas (#344): insert, shapes/pictures/text boxes inside, Fit/Expand/Scale, DOCX `wpc:wpc`, turns and flips as a whole; catalog 404/434 |
| 2026-10-11 | trivial | Quick Access Toolbar KeyTips and persisted enable/disable setting (#620) |
| 2026-10-11 | trivial | Progress log: mail-merge recipients from .xlsx/.xlsm/.ods (#334) |
| 2026-10-11 | trivial | Insert › Icons landed (#309): catalog 402/434 → 403/434 (92.9%) |
| 2026-10-11 | trivial | Enclose Characters (#297): catalog 403/434 (92.9%) |
| 2026-10-12 | minor | Progress log: opaque custom XML store preservation, with synthetic package regressions and explicit limits |
| 2026-10-12 | minor | Preserve imported TOC ranges and retain #538 refresh/undo/save coverage on current main; readiness unchanged |
| 2026-10-11 | trivial | Progress log: Customize Ribbon and the Quick Access Toolbar (#379) |
| 2026-10-11 | trivial | Omitted `w:pPrDefault` stays omitted across saves; explicit empty/default properties and later spacing edits remain writable. Synthetic preservation checks only; readiness estimates unchanged |
| 2026-10-11 | trivial | Progress log: Customize Keyboard (#368) |
| 2026-10-12 | trivial | Native saves protect existing temporary-name entries and originals on pre-replacement failure; synthetic macOS evidence, explicit durability/platform limits; readiness unchanged |
| 2026-10-11 | trivial | Word's common keyboard shortcuts (#330): 125 of ~250 |
| 2026-10-11 | trivial | Collapsed duplicate rows left by parallel merges |
| 2026-10-11 | trivial | Hungarian interface (`hu`): progress log and shipped languages |
| 2026-10-11 | trivial | Turkish interface (`tr`): progress log and shipped languages |
| 2026-10-11 | trivial | Progress log: eight more bibliography styles (#383) |
| 2026-10-10 | trivial | Progress log: Draw tab ink (#307) |
| 2026-10-10 | trivial | Draw Table and Eraser (#303): catalog 393/431 (91.2%) |
| 2026-10-10 | trivial | Progress log: charts, SmartArt and OLE objects kept on DOCX save (#319) |
| 2026-10-10 | trivial | Progress log: contour wrap (#354) |
| 2026-10-10 | trivial | Progress log: free rotation and flips (#332) |
| 2026-10-10 | trivial | Progress log: Windows OpenGL fallback without a DirectX 12 driver (#316) |
| 2026-10-10 | minor | Password-protected .docx (#281): files encrypted with a password (agile encryption) open and save; File › Info › Encrypt with Password |
| 2026-10-10 | minor | Relanded clipboard pane, table styles editor, Manage Styles, Asian typography (kinsoku), Group/Ungroup and Shape Effects (#264 #263 #270 #271 #267 #280): catalog 390/431 (90.5%) |
| 2026-10-10 | minor | Polish interface and proofing landed: Localization 25% → 27%, Proofing 35% → 40% |
| 2026-10-10 | minor | Merged main: catalog 384/430 (89.3%), 431 commands; Paste Special, Advanced Find, Column Selection, Style Inspector, custom table styles, gridlines, zoom buttons, touchpad scrolling, File Info, Serbian landed; mainstream 54→55% |
| 2026-10-10 | minor | Readiness table with hours per audience; full number restored to the additive weighted sum (~47% → ~60%): method aligned with the standard, no new evidence; beta distance back to ~15 points and ~150–230 h |
| 2026-10-10 | minor | Mainstream practitioner (~54%) and essentials user (~63%) numbers added; full number recomputed 60% → ~47% with the standard's discounts; beta distance now ~28 points and ~450–700 h; stage stays alpha |
| 2026-10-10 | minor | Alpha gate checked (six core workflows pass); stage stays alpha |
| 2026-10-10 | major | Full re-measure; restructured to the progress-docs standard (stage banner, two numbers, dimensions, languages, upcoming, progress log); parity tables moved to `docs/target-app-parity.md`, milestones to `docs/roadmap.md` |
| 2026-10-09 | minor | Recently landed: RTL, Ukrainian and Brazilian Portuguese |
| 2026-10-06 | major | First honest estimate: 88% catalog, ~62% real parity, alpha ~85% of the way |
