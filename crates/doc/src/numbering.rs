//! Lists: abstract numbering definitions (9 levels each), numbering instances, and the counter
//! state used to compute list labels.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::props::{Align, CharProps};
use crate::section::NumFormat;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum LevelSuffix {
    #[default]
    Tab,
    Space,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Level {
    pub start: u32,
    pub format: NumFormat,
    /// Label template: `%1.`, `%1.%2.`, or the bullet character.
    pub text: String,
    pub align: Align,
    /// Left indent of the text, points.
    pub indent: f32,
    /// Hanging indent (label sits this far left of `indent`), points.
    pub hanging: f32,
    pub suffix: LevelSuffix,
    /// Label formatting (bullet font etc.).
    pub chr: CharProps,
    /// Restart after a higher level (true = after any higher level, the default).
    pub restart: bool,
    /// Restart only after this level (1-based, Word's `w:lvlRestart`): a level 3 that restarts
    /// after level 1 keeps counting across level 2 items. `None` restarts after the level just
    /// above. Ignored when `restart` is false.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart_after: Option<u8>,
    /// The tab stop that follows the number (Word's "Add tab stop at"), points from the
    /// paragraph's left edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<f32>,
    /// Show all levels as decimal (legal numbering).
    pub legal: bool,
    /// Paragraph style linked to this level (e.g. Heading 1 for outline numbering).
    pub style: Option<String>,
}

impl Default for Level {
    fn default() -> Self {
        Level {
            start: 1,
            format: NumFormat::Decimal,
            text: "%1.".into(),
            align: Align::Left,
            indent: 36.0,
            hanging: 18.0,
            suffix: LevelSuffix::Tab,
            chr: CharProps::default(),
            restart: true,
            restart_after: None,
            tab: None,
            legal: false,
            style: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AbstractNum {
    pub id: u32,
    pub name: Option<String>,
    /// Word's stable identity for this abstract numbering definition (`w:nsid`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nsid: Option<String>,
    /// Numbering mode (`singleLevel`, `multilevel`, or `hybridMultilevel`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multi_level_type: Option<String>,
    /// Word's template identity (`w:tmpl`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    pub levels: Vec<Level>,
    /// The list starts over after each section break, continuous or not (Word 2013's
    /// `w15:restartNumberingAfterBreak`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub restart_after_section_break: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Num {
    pub id: u32,
    pub abstract_id: u32,
    /// Per-level start overrides (level, start).
    pub start_overrides: Vec<(u8, u32)>,
    /// Levels this list defines itself instead of taking them from its abstract list (level,
    /// definition): Word's `w:lvlOverride/w:lvl`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub level_overrides: Vec<(u8, Level)>,
}

impl Num {
    /// This list's own definition of `level`, else its abstract list's.
    fn level<'a>(&'a self, abstract_num: Option<&'a AbstractNum>, level: u8) -> Option<&'a Level> {
        self.level_overrides.iter().find(|(i, _)| *i == level).map(|(_, l)| l).or_else(|| abstract_num?.levels.get(level as usize))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Numbering {
    pub abstracts: Vec<AbstractNum>,
    pub nums: Vec<Num>,
}

/// Built-in list kinds for the Bullets / Numbering / Multilevel galleries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListKind {
    /// • ○ ▪ repeating.
    Bullet,
    /// A specific bullet character.
    BulletChar(char),
    /// 1. a. i.
    Numbered,
    /// 1) a) i)
    NumberedParen,
    /// I. A. 1.
    Outline,
    /// A. B. C.
    UpperLetter,
    /// a) b) c)
    LowerLetter,
    /// a. b. c.
    LowerLetterDot,
    /// i. ii. iii.
    LowerRoman,
    /// 1. 1.1. 1.1.1.
    Legal,
    /// ๑. ก. 1. (Thai digits)
    ThaiNumbers,
    /// ก. ๑. 1. (Thai letters)
    ThaiLetters,
    /// หนึ่ง. ก. ๑. (Thai number words)
    ThaiCounting,
    /// ๑. ๑.๑. ๑.๑.๑. ([`ListKind::Legal`] in Thai digits)
    ThaiLegal,
    /// ๑. ก. (๑) (ก)
    ThaiOutline,
    /// 1. 1.1 1.1.1 (ก) (1): as Thai official documents are numbered.
    Hierarchical,
    /// ๑. ๑.๑ ๑.๑.๑ (ก) (๑): [`ListKind::Hierarchical`] in Thai digits.
    ThaiHierarchical,
    /// (1) (2) (3)
    ParenDecimal,
    /// (๑) (๒) (๓)
    ParenThaiNumbers,
    /// (ก) (ข) (ค)
    ParenThaiLetters,
}

impl ListKind {
    pub fn parse(s: &str) -> Option<ListKind> {
        Some(match s {
            "bullet" => ListKind::Bullet,
            "numbered" | "number" => ListKind::Numbered,
            "numberedParen" => ListKind::NumberedParen,
            "outline" => ListKind::Outline,
            "upperLetter" => ListKind::UpperLetter,
            "lowerLetter" => ListKind::LowerLetter,
            "lowerLetterDot" => ListKind::LowerLetterDot,
            "lowerRoman" => ListKind::LowerRoman,
            "legal" | "multilevel" => ListKind::Legal,
            "thaiNumbers" => ListKind::ThaiNumbers,
            "thaiLetters" => ListKind::ThaiLetters,
            "thaiCounting" => ListKind::ThaiCounting,
            "thaiLegal" => ListKind::ThaiLegal,
            "thaiOutline" => ListKind::ThaiOutline,
            "hierarchical" => ListKind::Hierarchical,
            "thaiHierarchical" => ListKind::ThaiHierarchical,
            "parenDecimal" => ListKind::ParenDecimal,
            "parenThaiNumbers" => ListKind::ParenThaiNumbers,
            "parenThaiLetters" => ListKind::ParenThaiLetters,
            s if s.chars().count() == 1 => ListKind::BulletChar(s.chars().next()?),
            _ => return None,
        })
    }
    pub fn is_bullet(self) -> bool {
        matches!(self, ListKind::Bullet | ListKind::BulletChar(_))
    }
}

fn bullet_level(i: usize, c: char) -> Level {
    Level {
        format: NumFormat::Bullet,
        text: c.to_string(),
        indent: 36.0 * (i as f32 + 1.0),
        hanging: 18.0,
        chr: CharProps {
            font: match c {
                '•' | '▪' | '○' => Some("Arial".into()),
                // Plain text characters (a dash bullet) use the paragraph's font.
                c if c.is_ascii() || c == '–' => None,
                _ => Some("Segoe UI Symbol".into()),
            },
            ..CharProps::default()
        },
        ..Level::default()
    }
}

/// The bullet a level of a plain bulleted list shows: • ○ ▪ repeating (`level` is zero-based).
pub fn default_bullet(level: usize) -> char {
    match level % 3 {
        0 => '•',
        1 => '○',
        _ => '▪',
    }
}

/// Level `i` (0-8) of a list numbered as Thai official documents are, its digits in `digits`:
/// "1." "1.1" "1.1.1", then "(ก)" "(1)" "ก)" "1)" "ก." "1.". Each label starts where the text of
/// the level above starts. (From KhianKrub.)
fn hierarchical_level(i: usize, digits: NumFormat) -> Level {
    let n = i + 1;
    let (format, text) = match i {
        0 => (digits, "%1.".to_string()),
        1 | 2 => (digits, (1..=n).map(|k| format!("%{k}")).collect::<Vec<_>>().join(".")),
        3 => (NumFormat::ThaiLetters, format!("(%{n})")),
        4 => (digits, format!("(%{n})")),
        5 => (NumFormat::ThaiLetters, format!("%{n})")),
        6 => (digits, format!("%{n})")),
        7 => (NumFormat::ThaiLetters, format!("%{n}.")),
        _ => (digits, format!("%{n}.")),
    };
    // Room for each label at Thai body sizes (16-20 pt), so a wide one doesn't push its text to
    // the next stop.
    let width = |i: usize| match i {
        0 => 27.0,
        2 => 54.0,
        _ => 36.0,
    };
    Level { format, text, indent: (0..n).map(width).sum(), hanging: width(i), ..Level::default() }
}

/// Nine levels for a list kind.
pub fn levels_for(kind: ListKind) -> Vec<Level> {
    (0..9)
        .map(|i| {
            let ind = 36.0 * (i as f32 + 1.0);
            let cyc = |a: NumFormat, b: NumFormat, c: NumFormat| match i % 3 {
                0 => a,
                1 => b,
                _ => c,
            };
            let lvl = |format: NumFormat, text: String| Level { format, text, indent: ind, hanging: 18.0, ..Level::default() };
            let n = i + 1;
            match kind {
                ListKind::Bullet => bullet_level(i, default_bullet(i)),
                ListKind::BulletChar(c) => bullet_level(i, if i == 0 { c } else { default_bullet(i) }),
                ListKind::Numbered => lvl(cyc(NumFormat::Decimal, NumFormat::LowerLetter, NumFormat::LowerRoman), format!("%{n}.")),
                ListKind::NumberedParen => lvl(cyc(NumFormat::Decimal, NumFormat::LowerLetter, NumFormat::LowerRoman), format!("%{n})")),
                ListKind::UpperLetter => lvl(cyc(NumFormat::UpperLetter, NumFormat::LowerLetter, NumFormat::LowerRoman), format!("%{n}.")),
                ListKind::LowerLetter => lvl(cyc(NumFormat::LowerLetter, NumFormat::LowerRoman, NumFormat::Decimal), format!("%{n})")),
                ListKind::LowerLetterDot => lvl(cyc(NumFormat::LowerLetter, NumFormat::LowerRoman, NumFormat::Decimal), format!("%{n}.")),
                ListKind::LowerRoman => lvl(cyc(NumFormat::LowerRoman, NumFormat::LowerLetter, NumFormat::Decimal), format!("%{n}.")),
                ListKind::ThaiNumbers => lvl(cyc(NumFormat::ThaiNumbers, NumFormat::ThaiLetters, NumFormat::Decimal), format!("%{n}.")),
                ListKind::ThaiLetters => lvl(cyc(NumFormat::ThaiLetters, NumFormat::ThaiNumbers, NumFormat::Decimal), format!("%{n}.")),
                ListKind::ThaiCounting => lvl(cyc(NumFormat::ThaiCounting, NumFormat::ThaiLetters, NumFormat::ThaiNumbers), format!("%{n}.")),
                ListKind::Outline => {
                    let f = [NumFormat::UpperRoman, NumFormat::UpperLetter, NumFormat::Decimal, NumFormat::LowerLetter, NumFormat::LowerRoman]
                        .get(i)
                        .copied()
                        .unwrap_or(NumFormat::Decimal);
                    lvl(f, format!("%{n}."))
                }
                ListKind::Hierarchical => hierarchical_level(i, NumFormat::Decimal),
                ListKind::ThaiHierarchical => hierarchical_level(i, NumFormat::ThaiNumbers),
                ListKind::ParenDecimal => lvl(cyc(NumFormat::Decimal, NumFormat::ThaiLetters, NumFormat::Decimal), format!("(%{n})")),
                ListKind::ParenThaiNumbers => lvl(cyc(NumFormat::ThaiNumbers, NumFormat::ThaiLetters, NumFormat::ThaiNumbers), format!("(%{n})")),
                ListKind::ParenThaiLetters => lvl(cyc(NumFormat::ThaiLetters, NumFormat::Decimal, NumFormat::ThaiLetters), format!("(%{n})")),
                ListKind::ThaiOutline => {
                    let f = if i % 2 == 0 { NumFormat::ThaiNumbers } else { NumFormat::ThaiLetters };
                    let text = match i {
                        0 | 1 => format!("%{n}."),
                        2 | 3 => format!("(%{n})"),
                        _ => format!("%{n})"),
                    };
                    lvl(f, text)
                }
                ListKind::Legal | ListKind::ThaiLegal => {
                    let text: String = (1..=n).map(|k| format!("%{k}.")).collect();
                    // Not `w:isLgl`, which shows every level in Arabic digits.
                    let format = if kind == ListKind::ThaiLegal { NumFormat::ThaiNumbers } else { NumFormat::Decimal };
                    Level { format, text, indent: 18.0 + 25.0 * i as f32, hanging: 18.0 + 7.0 * i as f32, ..Level::default() }
                }
            }
        })
        .collect()
}

impl Numbering {
    pub fn num(&self, id: u32) -> Option<&Num> {
        self.nums.iter().find(|n| n.id == id)
    }
    pub fn abstract_of(&self, num: u32) -> Option<&AbstractNum> {
        let n = self.num(num)?;
        self.abstracts.iter().find(|a| a.id == n.abstract_id)
    }
    pub fn level(&self, num: u32, level: u8) -> Option<&Level> {
        if let Some((_, l)) = self.num(num)?.level_overrides.iter().find(|(i, _)| *i == level) {
            return Some(l);
        }
        self.abstract_of(num)?.levels.get(level as usize)
    }
    /// Create a new list of `kind`; returns the `num` id.
    pub fn add_list(&mut self, kind: ListKind) -> u32 {
        let aid = self.next_abstract_id();
        self.abstracts.push(AbstractNum { id: aid, name: None, levels: levels_for(kind), ..Default::default() });
        let nid = self.next_num_id();
        self.nums.push(Num { id: nid, abstract_id: aid, ..Default::default() });
        nid
    }
    /// An id no list definition has.
    pub fn next_abstract_id(&self) -> u32 {
        crate::free_id(self.abstracts.iter().map(|a| a.id), 0)
    }
    /// An id no list has (0 means "no list").
    pub fn next_num_id(&self) -> u32 {
        crate::free_id(self.nums.iter().map(|n| n.id), 1)
    }
    /// A new `num` that restarts numbering of an existing list.
    pub fn restart(&mut self, num: u32) -> Option<u32> {
        let source = self.num(num)?;
        let a = source.abstract_id;
        let level_overrides = source.level_overrides.clone();
        let nid = self.next_num_id();
        // Every level starts again at its own effective start, so a level this list defines itself keeps its start.
        let levels = self.abstracts.iter().find(|x| x.id == a).map_or(0, |x| x.levels.len());
        let start_overrides = (0..levels).filter_map(|i| self.level(num, i as u8).map(|l| (i as u8, l.start))).collect();
        self.nums.push(Num { id: nid, abstract_id: a, start_overrides, level_overrides });
        Some(nid)
    }
    /// Find an existing list whose first level matches `kind`, so consecutive bullet clicks reuse it.
    pub fn find_kind(&self, kind: ListKind) -> Option<u32> {
        let want = levels_for(kind);
        let first = want.first()?;
        self.nums
            .iter()
            .find(|n| self.abstract_of(n.id).and_then(|a| a.levels.first()).is_some_and(|l| l.format == first.format && l.text == first.text))
            .map(|n| n.id)
    }
}

/// Running list counters while walking a document in order.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Counters {
    /// Per abstract list: current value per level.
    state: HashMap<u32, [u32; 9]>,
    /// Which levels of which nums have started: a num's start override for a level applies on
    /// first use and again at each restart by that list (ECMA-376 Part 1, 17.9.27 startOverride).
    seen: HashMap<(u32, u8), bool>,
    /// Per abstract list: whether each level has counted yet (a value of 0 can be a real count when a
    /// level starts at 0).
    flags: HashMap<u32, [LevelFlags; 9]>,
    /// The last explicitly rendered label and template at each abstract-list level.
    labels: HashMap<(u32, u8), CountedLabel>,
}

#[derive(Debug, Clone, PartialEq)]
struct CountedLabel {
    label: Option<String>,
    levels: Vec<usize>,
    /// Whether the template that rendered the label starts with literal text.
    prefixed: bool,
}

/// Whether a level has counted yet, and the value its next item takes if a start override says so.
#[derive(Default, Debug, Clone, Copy, PartialEq)]
struct LevelFlags {
    started: bool,
    first: Option<u32>,
}

impl Counters {
    /// The current value of each level of `num`'s list (0 for a level not counted yet).
    pub fn values(&self, numbering: &Numbering, num: u32) -> Option<[u32; 9]> {
        let abs = numbering.abstract_of(num)?;
        Some(self.state.get(&abs.id).copied().unwrap_or([0; 9]))
    }

    /// Advance the counter for `num`/`level` and return the label (`"1."`, `"a)"`, `"•"`).
    pub fn next_label(&mut self, numbering: &Numbering, num: u32, level: u8) -> Option<(String, Level)> {
        let n = numbering.num(num)?;
        let abs = numbering.abstracts.iter().find(|a| a.id == n.abstract_id)?;
        self.next_label_from(n, abs, level)
    }

    /// A section ends: the lists that start over after a section break
    /// ([`AbstractNum::restart_after_section_break`]) do, every level, as if not used yet. A
    /// list's start overrides aren't applied again: after the break it counts from its levels'
    /// starts (measured in Word for Windows). Walks that count labels in document order
    /// call it after each paragraph that ends a section.
    pub fn section_break(&mut self, numbering: &Numbering) {
        for a in numbering.abstracts.iter().filter(|a| a.restart_after_section_break) {
            self.state.remove(&a.id);
            self.flags.remove(&a.id);
            self.labels.retain(|(id, _), _| *id != a.id);
        }
    }

    /// The values counted so far for `num`, including implicitly counted ancestors and zero starts.
    /// An unstarted level has no value even when its definition has a default start.
    pub fn counted_values(&self, numbering: &Numbering, num: u32) -> [Option<u32>; 9] {
        let Some(abs) = numbering.abstract_of(num) else { return [None; 9] };
        let (Some(values), Some(flags)) = (self.state.get(&abs.id), self.flags.get(&abs.id)) else { return [None; 9] };
        std::array::from_fn(|level| flags[level].started.then_some(values[level]))
    }

    fn next_label_from(&mut self, n: &Num, abs: &AbstractNum, level: u8) -> Option<(String, Level)> {
        let num = n.id;
        let lv = (level as usize).min(8);
        // This list's own definition of a level wins over its abstract list's.
        let level_def = |k: usize| n.level(Some(abs), k as u8);
        // A "none" level (Word's numFmt none) still counts and restarts the levels below it; only
        // its number reads as nothing, so its literal text ("RESPONSE:") shows.
        let def = level_def(lv)?.clone();
        // A level not restarted yet counts from its abstract list's start: one this list defines
        // itself counts on with the abstract list. A level a paragraph of this list restarts, by
        // counting above it, starts again at this list's start override for it, every time, or
        // else at the start of this list's definition of it (measured in Word for Windows).
        let start_of = |k: usize| abs.levels.get(k).or_else(|| level_def(k)).map_or(1, |l| l.start);
        let restart_at =
            |k: usize| n.start_overrides.iter().find(|(l, _)| *l as usize == k).map(|(_, s)| *s).or_else(|| level_def(k).map(|l| l.start));
        let st = self.state.entry(abs.id).or_insert([0; 9]);
        let fl = self.flags.entry(abs.id).or_default();
        // Only this level's override, not the num's others: the counters are shared by every
        // num of the abstract list, so restarting its other levels here would renumber
        // paragraphs of the other nums. A heading style can use one num for levels 1-4 and
        // another, with start overrides on every level, for 5-9; its first level-5 heading
        // must not restart the chapter count.
        if let std::collections::hash_map::Entry::Vacant(e) = self.seen.entry((num, lv as u8)) {
            e.insert(true);
            if let Some((_, start)) = n.start_overrides.iter().find(|(l, _)| *l as usize == lv)
                && let (Some(s), Some(f)) = (st.get_mut(lv), fl.get_mut(lv))
            {
                *s = 0;
                *f = LevelFlags { started: false, first: Some(*start) };
            }
        }
        // A level above that hasn't counted yet counts its first number here, as in Word: after
        // 1.1 and 1.2 with no level-1 item before them, the next level-1 item is 2, whether or not
        // the deeper level's text shows it.
        for (k, (v, f)) in st.iter_mut().zip(fl.iter_mut()).enumerate().take(lv) {
            if f.started {
                continue;
            }
            let start = match self.seen.entry((num, k as u8)) {
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(true);
                    n.start_overrides.iter().find(|(l, _)| *l as usize == k).map(|(_, s)| *s)
                }
                std::collections::hash_map::Entry::Occupied(_) => None,
            };
            *v = start.or(f.first).unwrap_or_else(|| start_of(k));
            *f = LevelFlags { started: true, first: None };
        }
        if let (Some(v), Some(f)) = (st.get_mut(lv), fl.get_mut(lv)) {
            *v = if f.started { v.saturating_add(1) } else { f.first.unwrap_or_else(|| start_of(lv)) };
            *f = LevelFlags { started: true, first: None };
        }
        // Deeper levels restart, unless they never restart or only restart after a level above
        // this one (Word's lvlRestart).
        for (d, (deeper, f)) in st.iter_mut().zip(fl.iter_mut()).enumerate().skip(lv + 1) {
            let restarts = level_def(d).is_none_or(|l| l.restart && l.restart_after.is_none_or(|k| lv < k as usize));
            if restarts {
                *deeper = 0;
                *f = LevelFlags { started: false, first: restart_at(d) };
                self.labels.remove(&(abs.id, d as u8));
            }
        }
        let vals = *st;
        let started = *fl;
        let numeric = def.format != NumFormat::Bullet;
        let label = if numeric { render_label(level_def, &def, &vals, &started) } else { def.text.clone() };
        // A "none" level shows its literal text, but has no number of its own for a reference to
        // show: it is kept as one that shows none.
        let counted = if def.format == NumFormat::None {
            CountedLabel { label: None, levels: Vec::new(), prefixed: false }
        } else {
            CountedLabel { label: numeric.then(|| label.clone()), levels: template_levels(&def.text), prefixed: template_prefixed(&def.text) }
        };
        self.labels.insert((abs.id, lv as u8), counted);
        Some((label, def))
    }
    /// Which levels of `num`'s list have counted a paragraph yet (a level never used has no
    /// number of its own to show in a reference).
    pub fn started(&self, numbering: &Numbering, num: u32) -> Option<[bool; 9]> {
        let abs = numbering.abstract_of(num)?;
        Some(std::array::from_fn(|k| self.labels.get(&(abs.id, k as u8)).is_some_and(|last| last.label.is_some())))
    }

    /// The label `level` of `num`'s list shows at this point of the walk, without counting: what
    /// the last paragraph at that level showed (`"14."` while walking clause 14's sub-clauses).
    /// `None` for a bullet or "none" level, or a level the list doesn't define.
    pub fn current_label(&self, numbering: &Numbering, num: u32, level: u8) -> Option<String> {
        let n = numbering.num(num)?;
        let abs = numbering.abstracts.iter().find(|a| a.id == n.abstract_id)?;
        if let Some(last) = self.labels.get(&(abs.id, level.min(8))) {
            return last.label.clone();
        }
        // A deeper item can count a level implicitly without rendering a paragraph there.
        let def = n.level(Some(abs), level.min(8))?;
        if matches!(def.format, NumFormat::None | NumFormat::Bullet) {
            return None;
        }
        let vals = self.state.get(&abs.id).copied().unwrap_or([0; 9]);
        let started = self.flags.get(&abs.id).copied().unwrap_or_default();
        Some(render_label(|k| n.level(Some(abs), k as u8), def, &vals, &started))
    }

    /// Levels shown by the last rendered label, or the current definition for an implicit level.
    pub fn current_template_levels(&self, numbering: &Numbering, num: u32, level: u8) -> Vec<usize> {
        if let Some(abs) = numbering.abstract_of(num)
            && let Some(last) = self.labels.get(&(abs.id, level.min(8)))
        {
            return last.levels.clone();
        }
        numbering.level(num, level.min(8)).map(|def| template_levels(&def.text)).unwrap_or_default()
    }

    /// Whether the template that rendered the last label at `level` starts with literal text
    /// ("Item %2"), or the current definition's for an implicit level.
    pub fn current_template_prefixed(&self, numbering: &Numbering, num: u32, level: u8) -> bool {
        if let Some(abs) = numbering.abstract_of(num)
            && let Some(last) = self.labels.get(&(abs.id, level.min(8)))
        {
            return last.prefixed;
        }
        numbering.level(num, level.min(8)).is_some_and(|def| template_prefixed(&def.text))
    }
}

fn placeholder_level(digit: char) -> Option<usize> {
    digit.to_digit(10).filter(|d| (1..=9).contains(d)).map(|d| (d - 1) as usize)
}

/// The zero-based levels a label template shows (`"%1.%2"` → `[0, 1]`, `"(%3)"` → `[2]`).
pub fn template_levels(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut chars = text.chars().take(MAX_LEVEL_TEXT).peekable();
    while let Some(c) = chars.next() {
        if c == '%'
            && let Some(k) = chars.peek().copied().and_then(placeholder_level)
        {
            chars.next();
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

/// Whether a label template starts with literal text rather than a `%1`-`%9` placeholder.
fn template_prefixed(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c != '%' || chars.next().and_then(placeholder_level).is_none())
}

/// Render a list label without advancing counters, retaining the existing hostile-input caps.
fn render_label<'a>(level_def: impl Fn(usize) -> Option<&'a Level>, def: &Level, vals: &[u32; 9], started: &[LevelFlags; 9]) -> String {
    let mut label = String::new();
    // Word's level text is short; .docx and the lists command already cap it at 64.
    let mut chars = def.text.chars().take(MAX_LEVEL_TEXT).peekable();
    while let Some(c) = chars.next() {
        if c == '%'
            && let Some(k) = chars.peek().copied().and_then(placeholder_level)
        {
            chars.next();
            let val = vals.get(k).copied().unwrap_or(0);
            let counted = started.get(k).is_some_and(|f| f.started);
            let level = level_def(k);
            let val = if counted { val } else { level.map_or(1, |l| l.start) };
            // Legal numbering (w:isLgl) shows every level in Arabic digits, whatever its own
            // format (二 of a Chinese outline becomes 2 in "2.1"); a "none" level stays empty.
            let fmt = match level.map_or(NumFormat::Decimal, |l| l.format) {
                f @ (NumFormat::DecimalZero | NumFormat::None) => f,
                _ if def.legal => NumFormat::Decimal,
                f => f,
            };
            // Word's list formats omit the number above 999,999 for these two formats
            // (MS-OI29500 §2.1.548(j)). Keep the counter and the rest of the label template.
            if val <= 999_999 || !matches!(fmt, NumFormat::CardinalText | NumFormat::OrdinalText) {
                label.push_str(&fmt.format(val));
            }
            if label.len() > MAX_LABEL_BYTES {
                break;
            }
        } else {
            label.push(c);
        }
    }
    label
}

/// Longest level text (in characters) expanded into a list label.
const MAX_LEVEL_TEXT: usize = 64;
/// Labels stop growing once they pass this many bytes.
const MAX_LABEL_BYTES: usize = 256;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_level_text_gives_a_bounded_label() {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Numbered);
        let huge = Level { format: NumFormat::UpperRoman, text: "%1".repeat(30_000), start: u32::MAX, ..Level::default() };
        if let Some(num) = n.nums.iter_mut().find(|x| x.id == id) {
            // The level's own start counts with a start override (as Word's lvlOverride reads).
            num.level_overrides = vec![(0, huge)];
            num.start_overrides = vec![(0, u32::MAX)];
        }
        let mut c = Counters::default();
        let label = c.next_label(&n, id, 0).unwrap().0;
        assert!(label.len() <= 512, "label is {} bytes", label.len());
        assert!(label.starts_with("MMMM"));
    }

    #[test]
    fn a_list_s_own_level_definitions_win() {
        // A specification's article numbers: level 1 counts parts with no label of its own, level 2
        // shows "part.article" with a zero-padded article (Word's lvlOverride/lvl).
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Numbered);
        let lvl = |format, text: &str| Level { format, text: text.into(), ..Level::default() };
        if let Some(num) = n.nums.iter_mut().find(|x| x.id == id) {
            num.level_overrides = vec![(1, lvl(NumFormat::Decimal, "")), (2, lvl(NumFormat::DecimalZero, "%2.%3"))];
        }
        let mut c = Counters::default();
        assert_eq!(c.next_label(&n, id, 1).unwrap().0, "");
        assert_eq!(c.next_label(&n, id, 2).unwrap().0, "1.01");
        assert_eq!(c.next_label(&n, id, 2).unwrap().0, "1.02");
        assert_eq!(c.next_label(&n, id, 1).unwrap().0, "");
        assert_eq!(c.next_label(&n, id, 2).unwrap().0, "2.01");
        // Levels it doesn't define still come from the abstract list; level 0 took its first number
        // with the first level-1 item, so this is its second.
        assert_eq!(c.next_label(&n, id, 0).unwrap().0, "2.");
        assert_eq!(n.level(id, 2).map(|l| l.format), Some(NumFormat::DecimalZero));
    }

    #[test]
    fn levels_restart_only_after_their_restart_level() {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Legal);
        if let Some(a) = n.abstracts.first_mut() {
            // Level 3 restarts only after level 1; level 2 never restarts.
            a.levels[2].restart_after = Some(1);
            a.levels[2].text = "(%3)".into();
            a.levels[1].restart = false;
        }
        let mut c = Counters::default();
        let mut l = |lv| c.next_label(&n, id, lv).unwrap().0;
        assert_eq!(l(0), "1.");
        assert_eq!(l(1), "1.1.");
        assert_eq!(l(2), "(1)");
        assert_eq!(l(1), "1.2.");
        assert_eq!(l(2), "(2)", "level 2 doesn't restart level 3");
        assert_eq!(l(0), "2.");
        assert_eq!(l(1), "2.3.", "level 2 never restarts");
        assert_eq!(l(2), "(1)", "level 1 restarts level 3");
    }

    #[test]
    fn a_level_starting_at_zero_counts_up() {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Numbered);
        if let Some(a) = n.abstracts.first_mut() {
            a.levels[0].start = 0;
        }
        let mut c = Counters::default();
        let labels: Vec<String> = (0..4).map(|_| c.next_label(&n, id, 0).unwrap().0).collect();
        assert_eq!(labels, ["0.", "1.", "2.", "3."]);
    }

    #[test]
    fn a_start_override_of_one_or_zero_is_honoured() {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Numbered);
        if let Some(a) = n.abstracts.first_mut() {
            a.levels[0].start = 5;
        }
        if let Some(num) = n.nums.iter_mut().find(|x| x.id == id) {
            num.start_overrides = vec![(0, 1)];
        }
        let mut c = Counters::default();
        let labels: Vec<String> = (0..2).map(|_| c.next_label(&n, id, 0).unwrap().0).collect();
        assert_eq!(labels, ["1.", "2."]);

        if let Some(num) = n.nums.iter_mut().find(|x| x.id == id) {
            num.start_overrides = vec![(0, 0)];
        }
        let mut c = Counters::default();
        let labels: Vec<String> = (0..3).map(|_| c.next_label(&n, id, 0).unwrap().0).collect();
        assert_eq!(labels, ["0.", "1.", "2."]);
    }

    #[test]
    fn numbered_labels() {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Numbered);
        let mut c = Counters::default();
        assert_eq!(c.next_label(&n, id, 0).unwrap().0, "1.");
        assert_eq!(c.next_label(&n, id, 0).unwrap().0, "2.");
        assert_eq!(c.next_label(&n, id, 1).unwrap().0, "a.");
        assert_eq!(c.next_label(&n, id, 1).unwrap().0, "b.");
        assert_eq!(c.next_label(&n, id, 0).unwrap().0, "3.");
        assert_eq!(c.next_label(&n, id, 1).unwrap().0, "a.");
        assert!(c.next_label(&n, 999, 0).is_none());
    }

    #[test]
    fn east_asian_labels_and_legal_numbering() {
        // A Chinese outline: 第一章, then "一、" items, and a legal level showing 1.1.
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Numbered);
        if let Some(a) = n.abstracts.first_mut() {
            a.levels[0] = Level { format: NumFormat::ChineseCounting, text: "第%1章".into(), ..Level::default() };
            a.levels[1] = Level { format: NumFormat::ChineseCounting, text: "%2、".into(), ..Level::default() };
            a.levels[2] = Level { format: NumFormat::ChineseCounting, text: "%1.%2.%3".into(), legal: true, ..Level::default() };
            a.levels[3] = Level { format: NumFormat::ChineseCounting, text: "（%4）".into(), ..Level::default() };
        }
        let mut c = Counters::default();
        let mut l = |lv| c.next_label(&n, id, lv).unwrap().0;
        assert_eq!(l(0), "第一章");
        assert_eq!(l(1), "一、");
        assert_eq!(l(1), "二、");
        assert_eq!(l(1), "三、");
        assert_eq!(l(2), "1.3.1", "legal numbering is decimal on every level");
        assert_eq!(l(3), "（一）");
        for _ in 0..9 {
            l(3);
        }
        assert_eq!(l(3), "（十一）");
        assert_eq!(l(0), "第二章");
    }

    #[test]
    fn legal_labels() {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Legal);
        let mut c = Counters::default();
        assert_eq!(c.next_label(&n, id, 0).unwrap().0, "1.");
        assert_eq!(c.next_label(&n, id, 1).unwrap().0, "1.1.");
        assert_eq!(c.next_label(&n, id, 2).unwrap().0, "1.1.1.");
        assert_eq!(c.next_label(&n, id, 1).unwrap().0, "1.2.");
    }

    #[test]
    fn restart_and_bullets() {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Numbered);
        let mut c = Counters::default();
        c.next_label(&n, id, 0);
        c.next_label(&n, id, 0);
        let r = n.restart(id).unwrap();
        assert_eq!(c.next_label(&n, r, 0).unwrap().0, "1.");
        let b = n.add_list(ListKind::Bullet);
        assert_eq!(c.next_label(&n, b, 0).unwrap().0, "•");
        assert_eq!(n.find_kind(ListKind::Bullet), Some(b));
    }

    #[test]
    fn restart_keeps_the_list_s_own_level_definitions() {
        let mut n = Numbering::default();
        let id = n.add_list(ListKind::Numbered);
        let own = Level { format: NumFormat::UpperRoman, text: "Part %1".into(), indent: 90.0, hanging: 40.0, start: 5, ..Level::default() };
        if let Some(num) = n.nums.iter_mut().find(|x| x.id == id) {
            num.level_overrides.push((0, own.clone()));
        }
        let r = n.restart(id).unwrap();
        assert_eq!(n.num(r).unwrap().level_overrides, vec![(0, own.clone())]);
        assert_eq!(n.level(r, 0), Some(&own));
        let mut c = Counters::default();
        assert_eq!(c.next_label(&n, r, 0).unwrap().0, "Part V");
    }
}
