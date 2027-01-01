//! Keyboard: typing, editing keys and command shortcuts (the user's custom keys from Customize
//! Keyboard first, then the registry's `shortcut` fields).

use egui::{Key, Modifiers};
use serde_json::{Value, json};

use crate::WordApp;

/// The registry's name for a key.
pub fn key_name(k: Key) -> Option<&'static str> {
    Some(match k {
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Enter => "Enter",
        Key::Tab => "Tab",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Escape => "Escape",
        Key::Space => "Space",
        Key::Insert => "Insert",
        Key::Equals | Key::Plus => "=",
        Key::Minus => "-",
        Key::Period => ".",
        Key::Comma => ",",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        _ => return None,
    })
}

/// A key with its modifiers as the registry writes shortcuts (`Mod+Shift+K`).
pub fn combo(m: Modifiers, key: &str, with_shift: bool) -> String {
    let mut s = String::new();
    if m.command {
        s.push_str("Mod+");
    }
    if m.ctrl && !m.command {
        s.push_str("Ctrl+");
    }
    if m.mac_cmd && m.ctrl {
        s.push_str("Ctrl+");
    }
    if m.alt {
        s.push_str("Alt+");
    }
    if m.shift && with_shift {
        s.push_str("Shift+");
    }
    s.push_str(key);
    s
}

/// Find and run the command bound to this key. Returns true if handled.
fn dispatch(app: &mut WordApp, key: Key, m: Modifiers) -> bool {
    // Word refreshes its current web page on F9; its Web Layout is the document-backed view in
    // Doc4Me. Other views keep F9's Update Field command.
    if key == Key::F9 && !m.ctrl && !m.command && !m.alt && !m.shift && app.session.view.mode == doc4me_layout::ViewMode::Web {
        let _ = app.run("web.refresh", json!({}));
        return true;
    }
    // In Outline view Alt+Shift+- collapses; elsewhere it types a nonbreaking hyphen.
    if key == Key::Minus && m.alt && m.shift && !m.ctrl && !m.command && app.session.view.mode == doc4me_layout::ViewMode::Outline {
        let _ = app.run("outline.collapse", json!({}));
        return true;
    }
    let Some(name) = key_name(key) else { return false };
    let reg = app.session.registry.clone();
    if let Some(spec) = app.session.keymap.resolve(&reg, &combo(m, name, true)) {
        let id = browsing(app, spec.id);
        if app.run(id, json!({})).is_ok() {
            crate::announce::after_shortcut(app, id);
        }
        return true;
    }
    // Shift extends caret movement; Shift+Backspace still erases (#707).
    if m.shift
        && let Some(spec) = app.session.keymap.resolve(&reg, &combo(m, name, false))
        && let Some(params) = shift_variant_params(spec.id)
    {
        let _ = app.run(spec.id, params);
        return true;
    }
    // The way back from an interface size that leaves no room to reach Options.
    if key == Key::Num0 && m.command && m.shift && !m.alt {
        return app.run("ui.resetInterfaceSize", json!({})).is_ok();
    }
    false
}

/// Ctrl+Page Down and Up go through what was last searched for, as in Word: from match to match
/// while there are any, else from page to page.
fn browsing<'a>(app: &WordApp, id: &'a str) -> &'a str {
    match id {
        "caret.nextPage" if !app.session.find.results.is_empty() => "edit.findNext",
        "caret.prevPage" if !app.session.find.results.is_empty() => "edit.findPrevious",
        // The engine command lists the objects; the key opens the pane that shows them.
        "arrange.selectionPane" => "ui.selectionPane",
        _ => id,
    }
}

/// How a command bound to a plain key runs when Shift is also held and nothing is bound to the
/// shifted combo: caret moves and table cell jumps extend the selection, Backspace erases as
/// usual (#707).
fn shift_variant_params(id: &str) -> Option<Value> {
    // Table cell jumps too: Shift+Alt+End selects to the end of the row, Shift+Alt+Page Down to
    // the bottom of the column.
    if id.starts_with("caret.") || matches!(id, "table.firstCellInRow" | "table.lastCellInRow" | "table.firstCellInColumn" | "table.lastCellInColumn")
    {
        Some(json!({"extend": true}))
    } else if id == "text.backspace" {
        Some(json!({}))
    } else {
        None
    }
}

/// F1–F12: shortcuts on these work without the canvas focused.
fn is_function_key(key: Key) -> bool {
    matches!(key, Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 | Key::F11 | Key::F12)
}

/// Keys while editing inside an equation. Returns true when handled.
fn equation_key(app: &mut WordApp, key: Key, m: Modifiers) -> bool {
    if m.command || m.alt || (m.ctrl && !cfg!(target_os = "macos")) {
        return false;
    }
    let (id, params) = match key {
        Key::ArrowLeft => ("equation.move", json!({"dir": "left"})),
        Key::ArrowRight => ("equation.move", json!({"dir": "right"})),
        Key::ArrowUp => ("equation.move", json!({"dir": "up"})),
        Key::ArrowDown => ("equation.move", json!({"dir": "down"})),
        Key::Home => ("equation.move", json!({"dir": "home"})),
        Key::End => ("equation.move", json!({"dir": "end"})),
        Key::Tab => ("equation.move", json!({"dir": if m.shift { "prev" } else { "next" }})),
        Key::Backspace => ("equation.backspace", json!({})),
        Key::Delete => ("equation.delete", json!({})),
        Key::Enter => ("equation.enter", json!({})),
        Key::Escape => ("equation.exit", json!({})),
        _ => return false,
    };
    let _ = app.run(id, params);
    true
}

/// The accents Word for Windows types with Ctrl and a punctuation key, then a letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Grave,
    Acute,
    Circumflex,
    Tilde,
    Umlaut,
    Ring,
    Ligature,
    Cedilla,
    Stroke,
}

/// What Ctrl (with Shift or Alt) and this key do in Word for Windows: start an accent, or type
/// ¿ and ¡ straight away. Shifted keys are read as US keyboards place them (Shift+6 is ^).
pub enum AccentKey {
    Dead(Accent),
    Char(char),
}

pub fn accent_key(key: Key, m: Modifiers) -> Option<AccentKey> {
    let ctrl = m.ctrl || (m.command && !cfg!(target_os = "macos"));
    if !ctrl || cfg!(target_os = "macos") {
        return None;
    }
    use AccentKey::{Char, Dead};
    Some(match (key, m.shift, m.alt) {
        (Key::Backtick, false, false) => Dead(Accent::Grave),
        (Key::Quote, false, false) => Dead(Accent::Acute),
        (Key::Num6, true, false) => Dead(Accent::Circumflex),
        (Key::Backtick, true, false) => Dead(Accent::Tilde),
        (Key::Semicolon | Key::Colon, true, false) => Dead(Accent::Umlaut),
        (Key::Num2, true, false) => Dead(Accent::Ring),
        (Key::Num7, true, false) => Dead(Accent::Ligature),
        (Key::Comma, false, false) => Dead(Accent::Cedilla),
        (Key::Slash, false, false) => Dead(Accent::Stroke),
        (Key::Slash | Key::Questionmark, true, true) => Char('¿'),
        (Key::Num1 | Key::Exclamationmark, true, true) => Char('¡'),
        _ => return None,
    })
}

/// The letter `c` with the accent, as Word composes it; `None` when the pair has no character.
pub fn compose(accent: Accent, c: char) -> Option<char> {
    let pick = |from: &str, to: &str| from.chars().position(|x| x == c).and_then(|i| to.chars().nth(i));
    match accent {
        Accent::Grave => pick("aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        Accent::Acute => pick("aeiouyAEIOUYdD", "áéíóúýÁÉÍÓÚÝðÐ"),
        Accent::Circumflex => pick("aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        Accent::Tilde => pick("anoANO", "ãñõÃÑÕ"),
        Accent::Umlaut => pick("aeiouyAEIOUY", "äëïöüÿÄËÏÖÜŸ"),
        Accent::Ring => pick("aA", "åÅ"),
        Accent::Ligature => pick("aAoOs", "æÆœŒß"),
        Accent::Cedilla => pick("cC", "çÇ"),
        Accent::Stroke => pick("oO", "øØ"),
    }
}

/// The command a paste with these modifiers runs: Word for Windows (Microsoft 365) pastes text only
/// on Mod+Shift+V and formatting on Mod+Alt+V; Word for Mac pastes formatting on ⌘⇧V and opens
/// Paste Special on ⌘⌥V.
fn paste_command(alt: bool, shift: bool) -> &'static str {
    match (alt, shift) {
        (true, true) => "edit.pasteText",
        (false, true) if cfg!(target_os = "macos") => "edit.pasteFormat",
        (false, true) => "edit.pasteText",
        (true, false) if cfg!(target_os = "macos") => "edit.pasteSpecial",
        (true, false) => "edit.pasteFormat",
        _ => "edit.paste",
    }
}

/// The digit a number key types (the main row or the keypad, which egui reports alike).
fn digit(key: Key) -> Option<char> {
    let d = match key {
        Key::Num0 => '0',
        Key::Num1 => '1',
        Key::Num2 => '2',
        Key::Num3 => '3',
        Key::Num4 => '4',
        Key::Num5 => '5',
        Key::Num6 => '6',
        Key::Num7 => '7',
        Key::Num8 => '8',
        Key::Num9 => '9',
        _ => return None,
    };
    Some(d)
}

/// Events for the focused canvas: text, editing keys, clipboard, IME. While keytips are showing
/// every key belongs to them (letters pick badges, Escape cancels), so nothing here runs.
pub fn canvas_events(app: &mut WordApp, ctx: &egui::Context) {
    if app.ui.keytips != crate::keytips::Phase::Off {
        return;
    }
    let events = ctx.input(|i| i.events.clone());
    let alt_codes = alt_codes_supported(ctx);
    if app.session.view.read_mode {
        // Read Mode is for navigation and selection, not typing into the document. The ribbon's
        // Edit Document button or Escape returns to Print Layout before editing.
        for e in &events {
            match e {
                // Escape leaves Read Mode, or first drops a page number being typed.
                egui::Event::Key { key: Key::Escape, pressed: true, .. } if !app.canvas.read_goto.is_empty() => app.canvas.read_goto.clear(),
                egui::Event::Key { key: Key::Escape, pressed: true, .. } => {
                    let _ = app.run("view.printLayout", json!({}));
                    break;
                }
                // Home / End: the first and last page; a page number, then Enter, goes to that page.
                egui::Event::Key { key: Key::Home, pressed: true, modifiers, .. } if modifiers.is_none() => crate::canvas::go_to_read_page(app, 0),
                egui::Event::Key { key: Key::End, pressed: true, modifiers, .. } if modifiers.is_none() => {
                    crate::canvas::go_to_read_page(app, usize::MAX)
                }
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if modifiers.is_none() && digit(*key).is_some() && app.canvas.read_goto.len() < 6 =>
                {
                    app.canvas.read_goto.extend(digit(*key));
                }
                egui::Event::Key { key: Key::Backspace, pressed: true, .. } => {
                    app.canvas.read_goto.pop();
                }
                egui::Event::Key { key: Key::Enter, pressed: true, .. } if !app.canvas.read_goto.is_empty() => {
                    let page: usize = std::mem::take(&mut app.canvas.read_goto).parse().unwrap_or(1);
                    crate::canvas::go_to_read_page(app, page.saturating_sub(1));
                }
                egui::Event::Key { key: Key::PageDown | Key::ArrowRight, pressed: true, modifiers, .. } if modifiers.is_none() => {
                    crate::canvas::turn_read_page(app, 1.0)
                }
                egui::Event::Key { key: Key::PageUp | Key::ArrowLeft, pressed: true, modifiers, .. } if modifiers.is_none() => {
                    crate::canvas::turn_read_page(app, -1.0)
                }
                egui::Event::Copy => {
                    let selected = app.session.selected_text();
                    if !selected.is_empty() {
                        ctx.copy_text(selected);
                    }
                }
                _ => {}
            }
        }
        return;
    }
    // An input method erased text, or tried to: the text after it is its replacement, not the Space key.
    let mut replacing = false;
    for e in events {
        match &e {
            egui::Event::Key { pressed: true, .. } => {
                app.canvas.swallow_text = false;
                app.canvas.alt_code_echo = None;
            }
            egui::Event::Text(_) if std::mem::take(&mut app.canvas.swallow_text) => continue,
            egui::Event::Text(t) => {
                if let Some(echo) = app.canvas.alt_code_echo.take()
                    && alt_code_echoed(app, &echo, t)
                {
                    continue;
                }
            }
            egui::Event::WindowFocused(false) => app.canvas.alt_code.clear(),
            _ => {}
        }
        // With NumLock off, keypad 5 is the Clear key; Alt with it selects the table.
        // Check before Alt-code input, which also uses Alt plus keypad digits.
        if let egui::Event::Key { key: Key::Clear, physical_key: Some(Key::Numpad5), pressed: true, modifiers, .. } = &e
            && modifiers.alt
            && !modifiers.ctrl
            && !modifiers.command
            && !modifiers.shift
        {
            let _ = app.run("table.selectTable", json!({}));
            continue;
        }
        if alt_codes && app.session.math.is_none() && alt_code_event(app, &e) {
            continue;
        }
        // Word assigns Ctrl+Alt+keypad-minus to Em Dash; the main-row
        // Ctrl+Alt+Minus remains the Optional Hyphen command in the regular keymap.
        if let egui::Event::Key { key: Key::Minus, physical_key: Some(Key::NumpadSubtract), pressed: true, modifiers, .. } = &e
            && (modifiers.ctrl || modifiers.command)
            && modifiers.alt
        {
            let _ = app.run("text.emDash", json!({}));
            continue;
        }
        // Ctrl+NumpadSubtract inserts an en dash. Keep the main-row Ctrl+Minus binding intact.
        if let egui::Event::Key { key: Key::Minus, physical_key: Some(Key::NumpadSubtract), pressed: true, modifiers, .. } = &e
            && (modifiers.ctrl || modifiers.command)
            && !modifiers.alt
            && !modifiers.shift
        {
            let _ = app.run("text.enDash", json!({}));
            continue;
        }
        // Word's unmodified NumpadDivide toggles Show Text Formatting in Outline view. The
        // physical key distinguishes it from the main-row slash, which remains text input.
        if let egui::Event::Key { key: Key::Slash, physical_key: Some(Key::NumpadDivide), pressed: true, modifiers, .. } = &e
            && modifiers.is_none()
            && app.session.view.mode == doc4me_layout::ViewMode::Outline
        {
            let _ = app.run("outline.showFormatting", json!({}));
            continue;
        }
        // Word's Alt+Shift+F12 selects the options button on a Table of Contents content
        // control. Other contexts keep their normal shortcut handling (including the citation
        // options sequence in the References tab).
        if let egui::Event::Key { key: Key::F12, pressed: true, modifiers, .. } = &e
            && modifiers.alt
            && modifiers.shift
            && !modifiers.command
            && !modifiers.ctrl
            && crate::toc_options::caret_in_toc_control(app)
        {
            let _ = app.execute("ui.tocOptions", json!({}));
            continue;
        }
        if app.ui.citation_options_pending
            && let egui::Event::Key { key: Key::Space, pressed: true, .. } = &e
        {
            app.ui.citation_options_pending = false;
            let _ = app.execute("ui.citationOptions", json!({}));
            app.canvas.swallow_text = true;
            continue;
        }
        if app.ui.citation_options_pending && matches!(&e, egui::Event::Key { pressed: true, .. }) {
            app.ui.citation_options_pending = false;
        }
        // In Word, Alt+Shift+F12 selects the citation options control and Space opens it.
        // Keep this separate from TOC, whose context opens its own options menu on the chord.
        if let egui::Event::Key { key: Key::F12, pressed: true, modifiers, .. } = &e
            && modifiers.alt
            && modifiers.shift
            && !modifiers.command
            && !modifiers.ctrl
            && crate::citation_options::caret_in_citation_content(app)
        {
            app.ui.citation_options_pending = true;
            continue;
        }
        // An Alt shortcut (Alt+Shift+D, Alt+F7…) may also send its key's text; it isn't typed.
        match &e {
            egui::Event::Key { pressed: true, .. } => {
                app.canvas.swallow_text = false;
                replacing = false;
            }
            egui::Event::Text(_) if std::mem::take(&mut app.canvas.swallow_text) => continue,
            _ => {}
        }
        if let egui::Event::Paste(t) = &e {
            // Copied picture files arrive as their paths: insert the pictures (#45).
            if app.session.math.is_none() && !ctx.input(|i| i.modifiers.alt) && crate::paste_picture::paste_named_files(app, t) {
                continue;
            }
        }
        // Desktop: Mod+V with no text on the clipboard sends no paste event, only the key's
        // release; paste the clipboard's picture then (#45), or the copied formatting for Paste
        // Formatting's keys. (The web reads pasted pictures itself.)
        if let egui::Event::Key { key: Key::V | Key::Paste, pressed: false, .. } = &e {
            if let Some((alt, shift)) = app.paste_keys.silent()
                && app.session.math.is_none()
                && app.services.clipboard_picture.is_some()
            {
                let _ = app.run(paste_command(alt, shift), json!({}));
            }
            continue;
        }
        // A composition begun in an equation that has been left since: what it still sends was for
        // the equation, not for the text around it.
        if let egui::Event::Ime(ime) = &e
            && app.canvas.ime_in_math
            && app.session.math.is_none()
        {
            match ime {
                egui::ImeEvent::DeleteSurrounding { .. } | egui::ImeEvent::DeleteSurroundingBytes { .. } => {
                    app.canvas.ime_preedit.clear();
                    continue;
                }
                egui::ImeEvent::Commit(_) => {
                    app.canvas.ime_preedit.clear();
                    app.canvas.ime_in_math = false;
                    continue;
                }
                _ => app.canvas.ime_in_math = false,
            }
        }
        if let egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) = &e {
            app.canvas.ime_in_math = app.session.math.is_some() && !text.is_empty();
        }
        if let egui::Event::Ime(egui::ImeEvent::DeleteSurrounding { before_chars, after_chars }) = &e {
            // The text after it replaces what it erases, also when the deletion is refused.
            replacing = *before_chars > 0 || *after_chars > 0;
            crate::ime_delete::delete(app, *before_chars, *after_chars);
            continue;
        }
        if let egui::Event::Ime(egui::ImeEvent::DeleteSurroundingBytes { before_bytes, after_bytes }) = &e {
            replacing = *before_bytes > 0 || *after_bytes > 0;
            crate::ime_delete::delete_bytes(app, *before_bytes, *after_bytes);
            continue;
        }
        // Editing an equation: text and editing keys go into it.
        if app.session.math.is_some() {
            // The text that comes for what an input method just erased is one undo step with it.
            if matches!(&e, egui::Event::Text(_) | egui::Event::Ime(egui::ImeEvent::Commit(_)) | egui::Event::Key { pressed: true, .. })
                && app.canvas.ime_math_erased.take() == Some(app.session.undo_depth())
                && !matches!(&e, egui::Event::Key { .. })
            {
                app.session.join_next_undo();
            }
            match &e {
                egui::Event::Text(t) => {
                    let m = ctx.input(|i| i.modifiers);
                    if !(m.command || t.is_empty() || (m.ctrl && !cfg!(target_os = "macos"))) && t.chars().all(|c| !c.is_control()) {
                        let _ = app.run("equation.type", json!({"text": t}));
                    }
                    continue;
                }
                egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                    app.canvas.ime_preedit.clear();
                    app.canvas.ime_in_math = false;
                    if !text.is_empty() {
                        let _ = app.run("equation.type", json!({"text": text}));
                    }
                    continue;
                }
                egui::Event::Paste(t) => {
                    let _ = app.run("equation.type", json!({"text": t}));
                    continue;
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } if equation_key(app, *key, *modifiers) => continue,
                _ => {}
            }
        }
        match e {
            egui::Event::Text(t) => {
                let m = ctx.input(|i| i.modifiers);
                if m.command || (m.ctrl && !cfg!(target_os = "macos")) {
                    continue;
                }
                if t.chars().all(|c| !c.is_control()) && !t.is_empty() {
                    // Typing with a text box selected types into it.
                    crate::objects::enter_text_box(app);
                    // After a Ctrl+accent key the letter takes the accent (or comes as typed).
                    let t = match app.canvas.dead_accent.take() {
                        Some(a) => {
                            let mut cs = t.chars();
                            let first = cs.next().and_then(|c| compose(a, c));
                            first.map_or(t.clone(), |c| std::iter::once(c).chain(cs).collect())
                        }
                        None => t,
                    };
                    // The Space key ticks or clears the check box at the caret.
                    let replaces = std::mem::take(&mut replacing) || app.canvas.ime_erased.is_some();
                    if t == " " && !replaces && crate::content_controls::space(app) {
                        continue;
                    }
                    if crate::dialogs_smart_art::type_into(app, &t) {
                        continue;
                    }
                    crate::ime_delete::insert(app, &t);
                    // AutoComplete: the AutoText entry these letters begin, offered in a tip.
                    if !app.session.building_blocks.is_empty() {
                        app.canvas.autotext_tip =
                            app.session.run("insert.autoTextComplete", &json!({})).ok().and_then(|v| v.get("name")?.as_str().map(str::to_string));
                    }
                }
            }
            egui::Event::Ime(egui::ImeEvent::Preedit { text, active_range_chars }) => {
                app.canvas.ime_preedit = text;
                app.canvas.ime_caret = active_range_chars.map(|r| r.end);
            }
            egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                app.canvas.ime_preedit.clear();
                if !text.is_empty() {
                    // A committed composition targets a selected text box just like typed text;
                    // inserting at the body selection would replace the box's anchor instead.
                    crate::objects::enter_text_box(app);
                    if !crate::dialogs_smart_art::type_into(app, &text) {
                        crate::ime_delete::insert(app, &text);
                    }
                }
                crate::ime_delete::written(app, &text);
            }
            egui::Event::Paste(t) => {
                // Mod+Shift+V and Mod+Alt+V arrive as a paste too (the shell reads the clipboard).
                let m = ctx.input(|i| i.modifiers);
                let id = paste_command(m.alt, m.shift);
                let params = if id == "edit.pasteFormat" { json!({}) } else { json!({"text": t}) };
                let _ = app.run(id, params);
            }
            egui::Event::Copy | egui::Event::Cut => {
                // Mod+Alt+C (Word for Windows) or Mod+Shift+C arrive as a copy: Copy Formatting.
                let m = ctx.input(|i| i.modifiers);
                if matches!(e, egui::Event::Copy) && (m.shift || (m.alt && !cfg!(target_os = "macos"))) {
                    let _ = app.run("edit.copyFormat", json!({}));
                    continue;
                }
                // `WordApp::run` hands the copy to the system clipboard.
                let id = if matches!(e, egui::Event::Cut) { "edit.cut" } else { "edit.copy" };
                let _ = app.run(id, json!({}));
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                // Escape closes the dialog on top of the page; what it shows there (a match of Find)
                // stays selected.
                if key == Key::Escape && modifiers.is_none() && app.dialog.is_some() {
                    continue;
                }
                // Enter takes the AutoText entry the tip offers; any other key puts the tip away.
                if app.canvas.autotext_tip.take().is_some() && key == Key::Enter && modifiers.is_none() {
                    let _ = app.run("insert.autoTextComplete", json!({"apply": true}));
                    continue;
                }
                // Floating shape navigation (Ctrl+Alt+5): Tab goes from shape to shape.
                if key == Key::Tab && app.session.shape_nav && !(modifiers.command || modifiers.ctrl || modifiers.alt) {
                    let _ = app.run("select.floatingShapes", json!({"next": true, "back": modifiers.shift}));
                    continue;
                }
                // One Escape puts down both the highlighter and the Format Painter.
                if key == Key::Escape && (app.canvas.highlighter.is_some() || app.session.painter.is_some()) {
                    app.canvas.highlighter = None;
                    app.session.painter = None;
                    continue;
                }
                // The lasso selection and Ink Replay take Delete and Escape first.
                if crate::ink::key(app, key) {
                    continue;
                }
                // Escape puts the pen or eraser down (back to selecting).
                if key == Key::Escape && app.session.view.draw.mode != doc4me_engine::cmd::draw::DrawMode::Select {
                    app.canvas.ink = None;
                    let _ = app.run("draw.select", json!({}));
                    continue;
                }
                if key == Key::Escape && crate::table_pen::stop(app) {
                    continue;
                }
                // File › Options › Advanced: the Insert key switches overtype only when asked to.
                if key == Key::Insert && modifiers.is_none() {
                    if app.session.prefs.insert_key_overtype {
                        let _ = app.run("text.overtype", json!({}));
                    }
                    continue;
                }
                if crate::objects::key(app, key, modifiers) {
                    continue;
                }
                // Alt+Down opens the list or calendar of the content control the caret is in.
                if key == Key::ArrowDown
                    && modifiers.alt
                    && !(modifiers.command || modifiers.ctrl || modifiers.shift)
                    && crate::content_controls::open_list(app)
                {
                    continue;
                }
                // Word's Ctrl+accent keys.
                match accent_key(key, modifiers) {
                    Some(AccentKey::Dead(a)) => {
                        app.canvas.dead_accent = Some(a);
                        continue;
                    }
                    Some(AccentKey::Char(c)) => {
                        app.canvas.swallow_text = true;
                        let _ = app.run("text.insert", json!({"text": c.to_string()}));
                        continue;
                    }
                    None => {}
                }
                if !matches!(key, Key::Escape) && key_name(key).is_some_and(|n| n.len() > 1) {
                    // A named key (arrows, Enter…) cancels a waiting accent; letters use it.
                    app.canvas.dead_accent = None;
                }
                // Escape in a text box or WordArt selects the box itself, so Delete then removes
                // it. The anchor is just after the box's object character.
                if key == Key::Escape
                    && crate::canvas::in_text_box(app)
                    && let doc4me_doc::StoryRef::Part(id) = app.session.sel.focus.story
                    && let Some(end) = app.session.doc.text_box_anchor(id)
                    && let Some(off) = end.off.checked_sub(doc4me_doc::para::OBJ.len_utf8())
                {
                    let start = doc4me_doc::Pos { off, ..end.clone() };
                    let _ = app.run("select.range", json!({"anchor": start, "focus": end}));
                    continue;
                }
                if key == Key::Escape && matches!(app.session.sel.focus.story, doc4me_doc::StoryRef::Part(_)) && app.session.sel.is_collapsed() {
                    let _ = app.run("insert.closeHeader", json!({}));
                    continue;
                }
                if key == Key::Escape && modifiers.is_none() && leave_full_screen(app, ctx, true) {
                    continue;
                }
                let ran = dispatch(app, key, modifiers);
                // Some systems send the letter of a chord that does nothing (Alt+Y) too; it isn't
                // typed, as in Word. In browsers such text can be an accented letter.
                let stray = !cfg!(target_arch = "wasm32") && alt_codes && alt_only(&modifiers) && is_letter(key);
                app.canvas.swallow_text = ran && modifiers.alt || stray;
            }
            _ => {}
        }
    }
}

/// Whether Alt is free for codes and KeyTips: on a Mac, in a browser too, Option types accents.
pub(crate) fn alt_codes_supported(ctx: &egui::Context) -> bool {
    !cfg!(target_os = "macos") && ctx.os() != egui::os::OperatingSystem::Mac
}

fn alt_code_digit(key: Key) -> Option<char> {
    char::from_digit(
        match key {
            Key::Num0 => 0,
            Key::Num1 => 1,
            Key::Num2 => 2,
            Key::Num3 => 3,
            Key::Num4 => 4,
            Key::Num5 => 5,
            Key::Num6 => 6,
            Key::Num7 => 7,
            Key::Num8 => 8,
            Key::Num9 => 9,
            _ => return None,
        },
        10,
    )
}

/// A to Z.
pub(crate) fn is_letter(key: Key) -> bool {
    key_name(key).is_some_and(|name| matches!(name.as_bytes(), [c] if c.is_ascii_alphabetic()))
}

fn alt_only(m: &Modifiers) -> bool {
    m.alt && !m.ctrl && !m.shift && !m.command && !m.mac_cmd
}

fn alt_code_event(app: &mut WordApp, e: &egui::Event) -> bool {
    match e {
        egui::Event::Key { key, pressed: true, repeat, modifiers, .. } if alt_only(modifiers) => match alt_code_digit(*key) {
            Some(_) if *repeat => {
                app.canvas.swallow_text = true;
                true
            }
            Some(d) => {
                if app.canvas.alt_code.len() < 8 {
                    app.canvas.alt_code.push(d);
                }
                app.canvas.swallow_text = true;
                true
            }
            None => {
                app.canvas.alt_code.clear();
                false
            }
        },
        egui::Event::Key { key: Key::AltLeft | Key::AltRight, pressed: false, .. } => {
            finish_alt_code(app);
            false
        }
        egui::Event::ModifiersChanged(m) if !m.alt => {
            finish_alt_code(app);
            false
        }
        egui::Event::Key { pressed: true, .. } => {
            app.canvas.alt_code.clear();
            false
        }
        _ => false,
    }
}

#[derive(Clone, Debug)]
pub(crate) struct AltCodeEcho {
    typed: String,
    system_composes: bool,
    byte_code: bool,
}

fn finish_alt_code(app: &mut WordApp) {
    let code = std::mem::take(&mut app.canvas.alt_code);
    if code.is_empty() {
        return;
    }
    crate::objects::enter_text_box(app);
    let system_composes = cfg!(target_os = "windows");
    let mut params = json!({"code": code});
    if system_composes {
        let (ansi, oem) = doc4me_engine::cmd::text::system_code_pages();
        params = json!({"code": code, "ansi": ansi, "oem": oem});
        app.canvas.swallow_text = false;
    }
    if let Ok(result) = app.run("text.typeCode", params) {
        let byte_code = code.trim_start_matches('0').parse::<u32>().is_ok_and(|v| v <= 255);
        app.canvas.alt_code_echo =
            result.get("char").and_then(Value::as_str).map(|c| AltCodeEcho { typed: c.to_string(), system_composes, byte_code });
    }
}

fn alt_code_echoed(app: &mut WordApp, echo: &AltCodeEcho, text: &str) -> bool {
    if echo.typed == text {
        return true;
    }
    if !echo.system_composes {
        return false;
    }
    if echo.byte_code && text.chars().count() == 1 {
        let session = &app.session;
        let focus = session.sel.focus.clone();
        let start = focus.off.checked_sub(echo.typed.len());
        let ours = start
            .filter(|_| session.sel.is_collapsed())
            .filter(|start| session.doc.para_at(&focus).and_then(|p| p.text.get(*start..focus.off)) == Some(echo.typed.as_str()));
        if let Some(start) = ours {
            app.session.sel = doc4me_engine::Selection { anchor: doc4me_doc::Pos { off: start, ..focus.clone() }, focus };
            let _ = app.run("text.insert", json!({"text": text}));
        }
    }
    true
}

#[derive(Clone, Debug, Default)]
pub(crate) struct FieldAltCode {
    code: String,
    swallow_text: bool,
    echo: Option<AltCodeEcho>,
}

fn field_code_char(code: &str) -> Option<char> {
    use doc4me_engine::cmd::text::{alt_code_char, system_code_pages, system_oem_code_page};
    let (ansi, oem) = if cfg!(target_os = "windows") { system_code_pages() } else { (1252, system_oem_code_page()) };
    alt_code_char(code, ansi, oem)
}

fn alt_released(e: &egui::Event) -> bool {
    match e {
        egui::Event::Key { key: Key::AltLeft | Key::AltRight, pressed: false, .. } => true,
        egui::Event::ModifiersChanged(m) => !m.alt,
        _ => false,
    }
}

/// Rewrite this frame's events so Alt-code digits don't enter an egui text field, then add the
/// composed character on Alt release.
pub(crate) fn field_alt_codes(app: &mut WordApp, ctx: &egui::Context) {
    if !alt_codes_supported(ctx) || app.canvas.focused || !ctx.text_edit_focused() {
        app.canvas.field_alt_code = FieldAltCode::default();
        return;
    }
    let st = &mut app.canvas.field_alt_code;
    let events = ctx.input(|i| i.events.clone());
    let mut out = Vec::with_capacity(events.len() + 1);
    let mut changed = false;
    for e in events {
        match &e {
            egui::Event::Key { key, pressed: true, repeat, modifiers, .. } => {
                st.swallow_text = false;
                st.echo = None;
                match alt_code_digit(*key).filter(|_| alt_only(modifiers)) {
                    Some(d) => {
                        if !*repeat && st.code.len() < 8 {
                            st.code.push(d);
                        }
                        st.swallow_text = true;
                    }
                    None => st.code.clear(),
                }
            }
            egui::Event::Text(_) if std::mem::take(&mut st.swallow_text) => {
                changed = true;
                continue;
            }
            egui::Event::Text(t) => {
                if let Some(echo) = st.echo.take()
                    && (echo.typed == *t || echo.system_composes)
                {
                    changed = true;
                    if echo.typed != *t && echo.byte_code && t.chars().count() == 1 {
                        out.push(egui::Event::Key {
                            key: Key::Backspace,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        });
                        out.push(e);
                    }
                    continue;
                }
            }
            egui::Event::PointerButton { pressed: true, .. } => st.echo = None,
            egui::Event::WindowFocused(false) => st.code.clear(),
            _ => {}
        }
        let released = alt_released(&e);
        out.push(e);
        if released && !st.code.is_empty() {
            let code = std::mem::take(&mut st.code);
            let system_composes = cfg!(target_os = "windows");
            st.swallow_text = false;
            if let Some(c) = field_code_char(&code) {
                let byte_code = code.trim_start_matches('0').parse::<u32>().is_ok_and(|v| v <= 255);
                st.echo = Some(AltCodeEcho { typed: c.to_string(), system_composes, byte_code });
                out.push(egui::Event::Text(c.to_string()));
                changed = true;
            }
        }
    }
    if changed {
        ctx.input_mut(|i| i.events = out);
    }
}

/// Escape leaves Focus or Full Screen View, then Full Screen, once nothing nearer takes it: a
/// dialog, a menu or list, a drag, and on the page (`canvas`) a selection, which Escape collapses
/// first as in a normal window.
fn leave_full_screen(app: &mut WordApp, ctx: &egui::Context, canvas: bool) -> bool {
    let v = &app.session.view;
    let id = match (v.full_screen_view, v.focus_mode, v.full_screen) {
        (true, _, _) => "view.fullScreenView",
        (_, true, _) => "view.focus",
        (_, _, true) => "view.fullScreen",
        _ => return false,
    };
    let c = &app.canvas;
    let dragging = c.obj_drag.is_some() || c.table_resize.is_some() || c.table_drag.is_some() || c.link_from.is_some();
    // A held button cancels its drag only; egui has already dropped the drag itself.
    let held = ctx.input(|i| i.pointer.any_down());
    if app.dialog.is_some() || app.ui.backstage || dragging || held || egui::Popup::is_any_open(ctx) || (canvas && !app.session.sel.is_collapsed()) {
        return false;
    }
    app.run(id, json!({"value": false})).is_ok()
}

/// The keys a text field uses with Ctrl or ⌘ itself.
fn field_key(key: Key) -> bool {
    use Key::*;
    matches!(
        key,
        A | C | X | V | Z | Y | Backspace | Delete | Enter | Tab | Home | End | PageUp | PageDown | ArrowLeft | ArrowRight | ArrowUp | ArrowDown
    )
}

/// Command shortcuts when the canvas isn't focused but no text field is either.
pub fn global_shortcuts(app: &mut WordApp, ctx: &egui::Context) {
    // The Markdown Source pane is the document: its field takes the editing keys, Ctrl+S and the
    // like still run.
    let source = app.session.md_source.is_some() && ctx.memory(|m| m.has_focus(crate::md_source::field_id(app)));
    // Nothing runs under a dialog that is to be answered first (Customize Keyboard records the
    // keys pressed).
    if crate::windows::any_canvas_focused(app) || app.modal_open() {
        return;
    }
    // A box of the ribbon, a pane or the title bar has the keyboard: the shortcuts it doesn't use
    // itself still work. A dialog, a list or the File page keeps them all.
    let field = ctx.egui_wants_keyboard_input() && !source;
    if field && (app.dialog.is_some() || app.colors.is_some() || app.ui.backstage || app.file_dialog_open() || egui::Popup::is_any_open(ctx)) {
        return;
    }
    let ribbon = field && crate::ribbon_keys::field_on_ribbon(ctx);

    let events = ctx.input(|i| i.events.clone());
    for e in events {
        if let egui::Event::Key { key, pressed: true, modifiers, .. } = e
            && !((source || field) && field_key(key))
            && (!field || (!edits_field(key, modifiers) && works_in_field(app, key, modifiers, ribbon)))
            && (modifiers.command || is_function_key(key) || (key == Key::Escape && app.session.view.fills_screen()))
            && !(key == Key::Escape && modifiers.is_none() && leave_full_screen(app, ctx, false))
        {
            dispatch(app, key, modifiers);
            // A command for the text goes back to it, as clicking its button does; the box applies
            // what was typed in it.
            if ribbon {
                app.canvas.want_focus = true;
            }
        }
    }
}

/// The other keys a text box edits with: Ctrl+H, K, U and W erase in one, AltGr (Ctrl+Alt) types.
fn edits_field(key: Key, m: Modifiers) -> bool {
    key == Key::Escape || m.alt || matches!(key, Key::H | Key::K | Key::U | Key::W)
}

/// Whether a shortcut works while a box that isn't the page has the keyboard. The ribbon's boxes are
/// about the text on the page, so all do; elsewhere (a comment, a search) formatting keys would
/// change text the person isn't looking at.
fn works_in_field(app: &WordApp, key: Key, m: Modifiers, ribbon: bool) -> bool {
    let Some(name) = key_name(key) else { return false };
    let Some(spec) = app.session.keymap.resolve(&app.session.registry, &combo(m, name, true)) else { return false };
    ribbon
        || ["file.", "view.", "help."].iter().any(|p| spec.id.starts_with(p))
        || matches!(spec.id, "edit.find" | "edit.replace" | "edit.goto" | "edit.findNext" | "edit.findPrevious" | "review.spelling")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_c_and_ctrl_v_transfer_a_single_selected_shape_between_documents() {
        use std::cell::RefCell;
        use std::rc::Rc;

        use doc4me_engine::clip_transfer::{ExportOptions, SystemClip};

        let contents = Rc::new(RefCell::new(None::<SystemClip>));
        let services = || {
            let (put, get) = (contents.clone(), contents.clone());
            crate::Services {
                system_clipboard: Some(crate::system_clipboard::SystemClipboard {
                    formats: ExportOptions::default(),
                    set: Box::new(move |clip| {
                        *put.borrow_mut() = Some(clip.clone());
                        Ok(())
                    }),
                    get: Box::new(move || crate::system_clipboard::RichClipboard {
                        html: get.borrow().as_ref().map(|clip| clip.html.clone()),
                        rtf: None,
                    }),
                }),
                ..Default::default()
            }
        };

        let mut source = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services());
        source.run("insert.shape", json!({"kind": "star", "fill": "C00000", "width": 72.0, "height": 48.0})).unwrap();
        source.run("select.objects", json!({"index": 0})).unwrap();
        source
            .run("shape.format", json!({"fill": "13579B", "line": "2468AC", "lineWidth": 2.5, "rotation": 15.0, "alt": "A star", "title": "Star"}))
            .unwrap();
        source.run("select.objects", json!({"index": 0})).unwrap();
        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        assert!(dispatch(&mut source, Key::C, ctrl), "Ctrl+C resolves to Copy");

        let expected = source
            .session
            .clipboard
            .as_ref()
            .unwrap()
            .blocks
            .iter()
            .filter_map(doc4me_doc::Block::as_para)
            .flat_map(|p| &p.objects)
            .find(|o| matches!(o, doc4me_doc::InlineObject::Shape { .. }))
            .unwrap()
            .clone();
        assert!(contents.borrow().as_ref().is_some_and(|clip| clip.html.contains(doc4me_engine::clip_transfer::MARKER)));

        let mut target = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services());
        assert!(dispatch(&mut target, Key::V, ctrl), "Ctrl+V resolves to Paste");
        let pasted = target
            .session
            .doc
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|p| &p.objects)
            .find(|o| matches!(o, doc4me_doc::InlineObject::Shape { .. }))
            .unwrap();
        let (doc4me_doc::InlineObject::Shape { float: expected_float, .. }, doc4me_doc::InlineObject::Shape { float: pasted_float, .. }) =
            (&expected, pasted)
        else {
            panic!("Ctrl+V inserts the selected shape")
        };
        for (expected, pasted) in expected_float.effect.iter().zip(pasted_float.effect) {
            assert!((expected - pasted).abs() < 0.0001, "derived effect extent differs by less than one EMU: {expected} vs {pasted}");
        }
        let mut normalized = expected.clone();
        if let doc4me_doc::InlineObject::Shape { float, .. } = &mut normalized {
            float.effect = pasted_float.effect;
        }
        assert_eq!(pasted, &normalized, "the shortcut round trip preserves all persisted shape properties");
    }

    #[test]
    fn ctrl_c_and_ctrl_v_transfer_multiple_unique_drawings_between_documents() {
        use std::cell::RefCell;
        use std::rc::Rc;

        use doc4me_engine::clip_transfer::{ExportOptions, SystemClip};

        let contents = Rc::new(RefCell::new(None::<SystemClip>));
        let services = || {
            let (put, get) = (contents.clone(), contents.clone());
            crate::Services {
                system_clipboard: Some(crate::system_clipboard::SystemClipboard {
                    formats: ExportOptions::default(),
                    set: Box::new(move |clip| {
                        *put.borrow_mut() = Some(clip.clone());
                        Ok(())
                    }),
                    get: Box::new(move || crate::system_clipboard::RichClipboard {
                        html: get.borrow().as_ref().map(|clip| clip.html.clone()),
                        rtf: None,
                    }),
                }),
                ..Default::default()
            }
        };

        let mut source = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services());
        source.run("insert.shape", json!({"kind": "star", "fill": "C00000", "width": 72.0, "height": 48.0})).unwrap();
        source.run("caret.docEnd", json!({})).unwrap();
        source.run("insert.textBox", json!({"text": "boxed text"})).unwrap();
        let story = source
            .session
            .doc
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|p| &p.objects)
            .find_map(|o| match o {
                doc4me_doc::InlineObject::Shape { story: Some(id), .. } => Some(*id),
                _ => None,
            })
            .unwrap();
        let part = doc4me_doc::StoryRef::Part(story);
        let path = doc4me_doc::Path::top(0);
        source.session.sel = doc4me_engine::Selection {
            anchor: doc4me_doc::Pos { story: part, path: path.clone(), off: 0 },
            focus: doc4me_doc::Pos { story: part, path, off: source.session.doc.plain_text(part).len() },
        };
        source.run("format.bold", json!({})).unwrap();
        source.session.sel = doc4me_engine::Selection::caret(source.session.doc.end_of(doc4me_doc::StoryRef::Body));
        source.run("insert.shape", json!({"kind": "heart", "fill": "00A050", "width": 56.0, "height": 42.0})).unwrap();
        source.run("select.objects", json!({"index": 0})).unwrap();
        source
            .run("shape.format", json!({"fill": "13579B", "line": "2468AC", "lineWidth": 2.5, "rotation": 15.0, "alt": "A star", "title": "Star"}))
            .unwrap();
        source.run("select.objects", json!({"index": 2})).unwrap();
        source
            .run("shape.format", json!({"fill": "8642AC", "line": "135724", "lineWidth": 1.75, "rotation": 30.0, "alt": "A heart", "title": "Heart"}))
            .unwrap();
        source.run("select.objects", json!({"index": 0})).unwrap();
        source.run("select.addObject", json!({"index": 1})).unwrap();
        source.run("select.addObject", json!({"index": 2})).unwrap();
        let duplicate_added = source.session.also_selected[0].clone();
        source.session.also_selected.push(duplicate_added);
        source.session.also_selected.push(source.session.sel.anchor.clone());

        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        assert!(dispatch(&mut source, Key::C, ctrl), "Ctrl+C resolves to Copy");
        assert!(contents.borrow().as_ref().is_some_and(|clip| clip.html.contains(doc4me_engine::clip_transfer::MARKER)));
        let copied_count = source
            .session
            .clipboard
            .as_ref()
            .unwrap()
            .blocks
            .iter()
            .filter_map(doc4me_doc::Block::as_para)
            .flat_map(|p| &p.objects)
            .filter(|o| matches!(o, doc4me_doc::InlineObject::Shape { .. }))
            .count();
        assert_eq!(copied_count, 3, "the shortcut copies each selected object once");

        let mut target = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services());
        assert!(dispatch(&mut target, Key::V, ctrl), "Ctrl+V resolves to Paste");
        let pasted: Vec<_> = target
            .session
            .doc
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|p| &p.objects)
            .filter(|o| matches!(o, doc4me_doc::InlineObject::Shape { .. }))
            .collect();
        assert_eq!(pasted.len(), 3, "the shortcut transfers each selected drawing once");
        let pasted_text_box = pasted
            .iter()
            .find_map(|o| match o {
                doc4me_doc::InlineObject::Shape { story: Some(id), .. } => Some(*id),
                _ => None,
            })
            .unwrap();
        assert_eq!(target.session.doc.plain_text(doc4me_doc::StoryRef::Part(pasted_text_box)), "boxed text");
        let para = target.session.doc.para(doc4me_doc::StoryRef::Part(pasted_text_box), &doc4me_doc::Path::top(0)).unwrap();
        assert_eq!(para.props_of_char(0).bold, Some(true), "Ctrl+C/Ctrl+V keeps text box formatting");
        let fills: Vec<_> = pasted
            .iter()
            .filter_map(|o| match o {
                doc4me_doc::InlineObject::Shape { fill, story: None, .. } => Some(*fill),
                _ => None,
            })
            .collect();
        assert_eq!(fills, vec![Some(doc4me_doc::props::Rgb(19, 87, 155)), Some(doc4me_doc::props::Rgb(134, 66, 172))]);
    }

    #[test]
    fn shift_enter_dispatches_the_manual_line_break_command() {
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        let modifiers = Modifiers { shift: true, ..Default::default() };

        assert!(dispatch(&mut app, Key::Enter, modifiers));
        let paragraph = app.session.doc.para(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).expect("body paragraph");
        assert!(paragraph.text.contains(doc4me_doc::para::LINE_BREAK));
    }

    #[test]
    fn ctrl_shift_f7_refreshes_a_linked_field_from_the_document_canvas() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("doc4me-ks219-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("source.txt"), "Updated by the shortcut").unwrap();

        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        app.session.path = Some(dir.join("main.docx"));
        app.run("insert.field", json!({"instr": r#"INCLUDETEXT "source.txt""#, "result": "Old linked text"})).unwrap();
        app.session.sel = doc4me_engine::Selection::caret(doc4me_doc::Pos::body(0, 0));

        let ctx = egui::Context::default();
        let modifiers = Modifiers { ctrl: true, command: true, shift: true, ..Default::default() };
        let event = egui::Event::Key { key: Key::F7, physical_key: None, pressed: true, repeat: false, modifiers };
        ctx.run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), event], ..Default::default() }, |ui| {
            canvas_events(&mut app, ui.ctx())
        })
        .drop_without_applying_deltas();

        let field_result = app.session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).and_then(|p| {
            p.objects.iter().find_map(|o| match o {
                doc4me_doc::para::InlineObject::Field { instr, result, .. } if instr.starts_with("INCLUDETEXT") => Some(result.clone()),
                _ => None,
            })
        });
        assert_eq!(field_result.as_deref(), Some("Updated by the shortcut"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn f9_refreshes_web_layout_and_leaves_print_layout_to_update_fields() {
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        app.run("view.webLayout", json!({})).unwrap();
        let before = app.session.layout();

        let ctx = egui::Context::default();
        let event = egui::Event::Key { key: Key::F9, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::default() };
        ctx.run_ui(egui::RawInput { events: vec![event], ..Default::default() }, |ui| canvas_events(&mut app, ui.ctx()))
            .drop_without_applying_deltas();

        let after = app.session.layout();
        assert!(!std::sync::Arc::ptr_eq(&before, &after), "F9 rebuilds the Web Layout page");
        assert_eq!(app.session.view.mode, doc4me_layout::ViewMode::Web);
    }

    #[test]
    fn ime_preedit_is_not_inserted_until_the_input_method_commits_it() {
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        let ctx = egui::Context::default();
        let frame = |app: &mut crate::WordApp, event| {
            ctx.run_ui(egui::RawInput { events: vec![event], ..Default::default() }, |ui| canvas_events(app, ui.ctx()))
                .drop_without_applying_deltas();
        };

        frame(&mut app, egui::Event::Ime(egui::ImeEvent::Preedit { text: "かな".into(), active_range_chars: Some(0..2) }));
        assert_eq!(app.canvas.ime_preedit, "かな", "the composition remains visible as preedit");
        assert_eq!(app.session.doc.plain_text(doc4me_doc::StoryRef::Body), "", "preedit is not committed document text");

        frame(&mut app, egui::Event::Ime(egui::ImeEvent::Commit("仮名".into())));
        assert!(app.canvas.ime_preedit.is_empty(), "commit clears the composition");
        assert_eq!(app.session.doc.plain_text(doc4me_doc::StoryRef::Body), "仮名", "only the committed text enters the document");
    }

    #[test]
    fn ime_commit_enters_a_selected_text_box_without_replacing_it() {
        use doc4me_doc::{Pos, StoryRef};

        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        let id = app.run("insert.textBox", json!({"text": "Note: "})).unwrap()["story"].as_u64().unwrap() as u32;
        app.run("select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, '\u{fffc}'.len_utf8())})).unwrap();
        let body_before = app.session.doc.plain_text(StoryRef::Body);
        let ctx = egui::Context::default();
        let frame = |app: &mut crate::WordApp, event| {
            ctx.run_ui(egui::RawInput { events: vec![event], ..Default::default() }, |ui| canvas_events(app, ui.ctx()))
                .drop_without_applying_deltas();
        };

        frame(&mut app, egui::Event::Ime(egui::ImeEvent::Preedit { text: "かな".into(), active_range_chars: Some(0..2) }));
        assert_eq!(app.session.doc.plain_text(StoryRef::Part(id)), "Note: ", "preedit leaves the box's text unchanged");
        frame(&mut app, egui::Event::Ime(egui::ImeEvent::Commit("仮名".into())));
        assert!(app.canvas.ime_preedit.is_empty());
        assert_eq!(app.session.sel.focus.story, StoryRef::Part(id));
        assert_eq!(app.session.doc.plain_text(StoryRef::Part(id)), "Note: 仮名");
        assert_eq!(app.session.doc.plain_text(StoryRef::Body), body_before, "the text box's body anchor is preserved");
        assert!(app.session.doc.text_box_anchor(id).is_some());
    }

    #[test]
    fn printable_system_text_is_inserted_even_while_alt_is_held() {
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        let ctx = egui::Context::default();
        let alt = Modifiers { alt: true, ..Default::default() };
        ctx.run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(alt), egui::Event::Text("€".into())], ..Default::default() }, |ui| {
            canvas_events(&mut app, ui.ctx())
        })
        .drop_without_applying_deltas();

        assert_eq!(app.session.doc.plain_text(doc4me_doc::StoryRef::Body), "€", "OS-provided text is inserted without synthesizing Alt-code input");
    }

    #[test]
    fn paste_modifiers_follow_word_for_windows() {
        if cfg!(target_os = "macos") {
            return;
        }
        assert_eq!(paste_command(false, false), "edit.paste");
        assert_eq!(paste_command(false, true), "edit.pasteText");
        assert_eq!(paste_command(true, false), "edit.pasteFormat");
        assert_eq!(paste_command(true, true), "edit.pasteText");
    }

    #[test]
    fn ctrl_alt_c_and_v_copy_and_paste_formatting() {
        if cfg!(target_os = "macos") {
            return;
        }
        let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Bold plain")), crate::Services::default());
        a.run("select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 4}})).unwrap();
        a.run("format.bold", json!({})).unwrap();
        let ctx = egui::Context::default();
        let alt_ctrl = Modifiers { alt: true, ctrl: true, command: true, ..Default::default() };
        let frame = |a: &mut crate::WordApp, modifiers: Modifiers, e: egui::Event| {
            ctx.run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), e], ..Default::default() }, |ui| {
                canvas_events(a, ui.ctx())
            })
            .drop_without_applying_deltas();
        };
        frame(&mut a, alt_ctrl, egui::Event::Copy);
        a.run("select.range", json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 10}})).unwrap();
        frame(&mut a, alt_ctrl, egui::Event::Paste("clipboard text".into()));
        let p = a.session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).unwrap().clone();
        assert_eq!(p.text, "Bold plain", "formatting only, no text pasted");
        assert_eq!(p.props_of_char(6).bold, Some(true), "Ctrl+Alt+V pasted the bold");
        // Ctrl+Shift+V pastes the clipboard's text only.
        a.run("caret.docEnd", json!({})).unwrap();
        frame(&mut a, Modifiers { shift: true, ctrl: true, command: true, ..Default::default() }, egui::Event::Paste(" more".into()));
        assert_eq!(a.session.doc.plain_text(doc4me_doc::StoryRef::Body), "Bold plain more");
    }

    #[test]
    fn ctrl_accent_keys_compose_like_word() {
        if cfg!(target_os = "macos") {
            return;
        }
        let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        let ctx = egui::Context::default();
        let ctrl = |shift, alt| Modifiers { ctrl: true, command: true, shift, alt, ..Default::default() };
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let type_after = |a: &mut crate::WordApp, k: Key, m: Modifiers, letter: &str| {
            ctx.run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(m), key(k, m)], ..Default::default() }, |ui| {
                canvas_events(a, ui.ctx())
            })
            .drop_without_applying_deltas();
            if !letter.is_empty() {
                ctx.run_ui(
                    egui::RawInput {
                        events: vec![egui::Event::ModifiersChanged(Modifiers::NONE), egui::Event::Text(letter.into())],
                        ..Default::default()
                    },
                    |ui| canvas_events(a, ui.ctx()),
                )
                .drop_without_applying_deltas();
            }
        };
        for (k, m, letter) in [
            (Key::Backtick, ctrl(false, false), "e"),
            (Key::Quote, ctrl(false, false), "E"),
            (Key::Num6, ctrl(true, false), "o"),
            (Key::Backtick, ctrl(true, false), "n"),
            (Key::Semicolon, ctrl(true, false), "u"),
            (Key::Num2, ctrl(true, false), "a"),
            (Key::Num7, ctrl(true, false), "o"),
            (Key::Num7, ctrl(true, false), "s"),
            (Key::Comma, ctrl(false, false), "c"),
            (Key::Quote, ctrl(false, false), "d"),
            (Key::Slash, ctrl(false, false), "O"),
            (Key::Slash, ctrl(true, true), ""),
            (Key::Num1, ctrl(true, true), ""),
            (Key::Backtick, ctrl(false, false), "x"),
        ] {
            type_after(&mut a, k, m, letter);
        }
        assert_eq!(a.session.doc.plain_text(doc4me_doc::StoryRef::Body), "èÉôñüåœßçðØ¿¡x");
    }

    #[test]
    fn shift_backspace_still_erases() {
        assert_eq!(shift_variant_params("text.backspace"), Some(json!({})));
        assert_eq!(shift_variant_params("caret.left"), Some(json!({"extend": true})));
        assert_eq!(shift_variant_params("table.lastCellInRow"), Some(json!({"extend": true})));
        assert_eq!(shift_variant_params("text.delete"), None);
    }

    #[test]
    fn keypad_and_main_minus_keep_their_distinct_word_actions() {
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("text")), crate::Services::default());
        app.run("caret.docEnd", json!({})).unwrap();
        let ctx = egui::Context::default();
        let modifiers = Modifiers { ctrl: true, command: true, alt: true, ..Default::default() };
        let frame = |app: &mut crate::WordApp, physical_key| {
            ctx.run_ui(
                egui::RawInput {
                    events: vec![
                        egui::Event::ModifiersChanged(modifiers),
                        egui::Event::Key { key: Key::Minus, physical_key, pressed: true, repeat: false, modifiers },
                    ],
                    ..Default::default()
                },
                |ui| canvas_events(app, ui.ctx()),
            )
            .drop_without_applying_deltas();
        };
        frame(&mut app, Some(Key::NumpadSubtract));
        frame(&mut app, Some(Key::Minus));
        assert_eq!(app.session.doc.plain_text(doc4me_doc::StoryRef::Body), "text—\u{00ad}");
    }

    #[test]
    fn keypad_ctrl_minus_inserts_en_dash_and_main_minus_still_zooms_out() {
        let mut keypad = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("text")), crate::Services::default());
        keypad.run("caret.docEnd", json!({})).unwrap();
        let keypad_ctx = egui::Context::default();
        let modifiers = Modifiers { ctrl: true, command: true, ..Default::default() };
        let keypad_minus = egui::Event::Key { key: Key::Minus, physical_key: Some(Key::NumpadSubtract), pressed: true, repeat: false, modifiers };
        keypad_ctx
            .run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), keypad_minus], ..Default::default() }, |ui| {
                canvas_events(&mut keypad, ui.ctx())
            })
            .drop_without_applying_deltas();
        assert_eq!(keypad.session.doc.plain_text(doc4me_doc::StoryRef::Body), "text–");

        let mut main = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("text")), crate::Services::default());
        main.run("caret.docEnd", json!({})).unwrap();
        let main_ctx = egui::Context::default();
        let zoom_before = main.session.view.zoom;
        let main_minus = egui::Event::Key { key: Key::Minus, physical_key: Some(Key::Minus), pressed: true, repeat: false, modifiers };
        main_ctx
            .run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), main_minus], ..Default::default() }, |ui| {
                canvas_events(&mut main, ui.ctx())
            })
            .drop_without_applying_deltas();
        assert_eq!(main.session.doc.plain_text(doc4me_doc::StoryRef::Body), "text", "the main-row minus does not insert an en dash");
        assert!(main.session.view.zoom < zoom_before, "the main-row Ctrl+Minus still zooms out");
    }

    #[test]
    fn keypad_divide_toggles_outline_formatting_without_claiming_main_slash() {
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Outline")), crate::Services::default());
        app.run("view.outline", json!({})).unwrap();
        let ctx = egui::Context::default();
        let key = |app: &mut crate::WordApp, physical_key| {
            let modifiers = Modifiers::NONE;
            let event = egui::Event::Key { key: Key::Slash, physical_key, pressed: true, repeat: false, modifiers };
            ctx.run_ui(egui::RawInput { events: vec![event], ..Default::default() }, |ui| canvas_events(app, ui.ctx()))
                .drop_without_applying_deltas();
        };

        key(&mut app, Some(Key::NumpadDivide));
        assert!(app.session.view.outline.hide_formatting, "keypad divide hides character formatting");
        key(&mut app, Some(Key::Slash));
        assert!(app.session.view.outline.hide_formatting, "main-row slash does not toggle formatting");
        key(&mut app, Some(Key::NumpadDivide));
        assert!(!app.session.view.outline.hide_formatting, "a second keypad divide restores formatting");
    }

    #[test]
    fn alt_numlock_off_keypad_five_selects_the_entire_table() {
        let mut app = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        app.run("insert.table", json!({"rows": 2, "cols": 3})).unwrap();
        let ctx = egui::Context::default();
        let alt = Modifiers { alt: true, ..Default::default() };
        let digit = egui::Event::Key { key: Key::Num5, physical_key: Some(Key::Numpad5), pressed: true, repeat: false, modifiers: alt };
        ctx.run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(alt), digit], ..Default::default() }, |ui| {
            canvas_events(&mut app, ui.ctx())
        })
        .drop_without_applying_deltas();
        let cell = |p: &doc4me_doc::Pos| p.path.cell().map(|(_, r, c)| (r, c));
        assert_eq!(cell(&app.session.sel.anchor), cell(&app.session.sel.focus), "NumLock-on keypad 5 does not select the table");

        let clear = egui::Event::Key { key: Key::Clear, physical_key: Some(Key::Numpad5), pressed: true, repeat: false, modifiers: alt };
        ctx.run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(alt), clear], ..Default::default() }, |ui| {
            canvas_events(&mut app, ui.ctx())
        })
        .drop_without_applying_deltas();

        assert_eq!(cell(&app.session.sel.anchor), Some((0, 0)));
        assert_eq!(cell(&app.session.sel.focus), Some((1, 2)));
    }

    /// Shift+Alt+End selects to the end of the table row, Shift+Alt+Page Down to the bottom of the
    /// column, through the keyboard as the window gets it.
    #[test]
    fn shift_alt_end_and_page_down_select_a_row_and_a_column() {
        let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        a.run("insert.table", json!({"rows": 3, "cols": 3})).unwrap();
        let ctx = egui::Context::default();
        let key = |a: &mut crate::WordApp, key: Key| {
            let modifiers = Modifiers { alt: true, shift: true, ..Default::default() };
            let e = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            ctx.run_ui(egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), e], ..Default::default() }, |ui| {
                canvas_events(a, ui.ctx())
            })
            .drop_without_applying_deltas();
        };
        let cell = |p: &doc4me_doc::Pos| p.path.cell().map(|(_, r, c)| (r, c));
        key(&mut a, Key::End);
        assert_eq!((cell(&a.session.sel.anchor), cell(&a.session.sel.focus)), (Some((0, 0)), Some((0, 2))), "the row");
        a.run("table.firstCellInRow", json!({})).unwrap();
        key(&mut a, Key::PageDown);
        assert_eq!((cell(&a.session.sel.anchor), cell(&a.session.sel.focus)), (Some((0, 0)), Some((2, 0))), "the column");
    }
}

#[cfg(test)]
#[path = "window_tests/keys.rs"]
mod window_keys;
