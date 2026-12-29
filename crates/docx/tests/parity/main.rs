//! How .docx files are read and written, checked against the tests of WordCraft (MIT OR
//! Apache-2.0, see NOTICE), which Doc4Me's reader and writer are ported from. Behaviour that
//! differs on purpose is pinned by the other test targets instead.
#![allow(dead_code, unused_imports)]
#![allow(clippy::all)]

mod alt_chunks;
mod bidi_runs;
mod cell_margin_inheritance;
mod char_units;
mod citations;
mod comment_save_cost;
mod complex_script_inheritance;
mod content_controls;
mod craft_zip;
mod drawing_payload;
mod east_asian_lang;
mod east_asian_layout;
mod fixtures;
mod glossary;
mod ligatures;
mod line_numbering;
mod malformed;
mod nested_block_controls;
mod note_comments;
mod passthrough;
mod roundtrip;
mod run_props;
mod section_line_numbering;
mod section_text_direction;
mod settings_merge;
mod strict_drawings;
mod text_boxes;
mod twips_wrap;
mod vml_shapes;
mod word_xml;
mod wordml2003_write;
