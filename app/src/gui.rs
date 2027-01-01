// SPDX-License-Identifier: MIT
//! Rename window: rules on top, live preview below.

use crate::WINDOW_CLASS;
use crate::apply::{self, Journal, Order};
use crate::rules::{self, Case, Rules, Status};
use lbf_core::{AppPaths, settings as cfg};
use lbf_i18n::{Arg, num, tr, tr_args};
use lbf_ui::dialogs::{self, Icon};
use lbf_ui::layout::Rect;
use lbf_ui::listview::Align;
use lbf_ui::theme::TextColor;
use lbf_ui::tray;
use lbf_ui::window::{self, WindowSpec};
use lbf_ui::{Ctl, EditOpts, Flow, Handler, ListView, NMHDR, Win};
use lbf_win::registry::{HKEY_CURRENT_USER, RegKey};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use windows::Win32::Foundation::{LPARAM, LRESULT};
use windows::Win32::UI::Controls::{
    CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDRF_DODEFAULT, CDRF_NEWFONT, CDRF_NOTIFYITEMDRAW, LVN_GETDISPINFOW, NM_CUSTOMDRAW, NMLVCUSTOMDRAW,
};
use windows::Win32::UI::WindowsAndMessaging::EN_CHANGE;

const ID_ADD: u16 = 100;
const ID_ADD_FOLDER: u16 = 101;
const ID_CLEAR: u16 = 102;
const ID_UNDO: u16 = 103;
const ID_APPLY: u16 = 104;
const ID_LIST: u16 = 105;
const ID_STATUS: u16 = 106;
const ID_INTEGRATE: u16 = 107;
const ID_CASE: u16 = 108;
const ID_HINT: u16 = 109;
// Rule edits 120.., checkboxes 140.., labels 160..
const E_FIND: u16 = 120;
const E_REPLACE: u16 = 121;
const E_PREFIX: u16 = 122;
const E_SUFFIX: u16 = 123;
const E_START: u16 = 124;
const E_STEP: u16 = 125;
const E_DIGITS: u16 = 126;
const E_SEP: u16 = 127;
const E_RM_FIRST: u16 = 128;
const E_RM_LAST: u16 = 129;
const E_EXT: u16 = 130;
const C_REGEX: u16 = 140;
const C_CASE: u16 = 141;
const C_TRANSLIT: u16 = 142;
const C_NUMBER: u16 = 143;
const C_NUM_END: u16 = 144;
const C_TRIM: u16 = 145;
const C_EXT_LOWER: u16 = 146;
const TIMER_BATCH: usize = 1;
const VERB_FILES: &str = r"Software\Classes\*\shell\LBFRename";
const VERB_DIRS: &str = r"Software\Classes\Directory\shell\LBFRename";

struct Item {
    path: PathBuf,
    is_dir: bool,
    new_name: String,
    status: Status,
}

struct Ui {
    add: Ctl,
    add_folder: Ctl,
    clear: Ctl,
    undo: Ctl,
    apply: Ctl,
    edits: Vec<(u16, Ctl, Ctl)>, // (id, label, edit)
    checks: Vec<(u16, Ctl)>,
    case: Ctl,
    list: ListView,
    status: Ctl,
    hint: Ctl,
    integrate: Ctl,
}

struct App {
    paths: AppPaths,
    rules: Rules,
    items: Vec<Item>,
    ui: Option<Ui>,
    meta: HashMap<PathBuf, (String, String, String, u32, u32)>, // date, jalali, taken, w, h
    /// The names in each item's folder, in lower case.
    folders: HashMap<PathBuf, HashSet<String>>,
    pending: Vec<PathBuf>,
    start_args: Vec<String>,
    /// The names shown belong to the rules shown (false while the regular expression is broken).
    valid: bool,
}

pub fn run(paths: AppPaths, args: Vec<String>) {
    let mut rules: Rules = cfg::load(&paths.settings_file());
    if rules.step == 0 {
        rules.start = 1;
        rules.step = 1;
        rules.digits = 2;
        rules.separator = " ".into();
    }
    let app = App { paths, rules, items: vec![], ui: None, meta: HashMap::new(), folders: HashMap::new(), pending: vec![], start_args: args, valid: true };
    let spec = WindowSpec {
        class: WINDOW_CLASS.into(),
        title: tr("app-title"),
        width: 1000,
        height: 660,
        min_width: 760,
        min_height: 480,
        accept_files: true,
        main: true,
        popup: false,
    };
    if let Ok(w) = window::create(spec, Box::new(app)) {
        window::show(w);
        lbf_ui::run();
    }
}

fn integrated() -> bool {
    lbf_win::registry::read_string(HKEY_CURRENT_USER, VERB_FILES, "MUIVerb").is_some()
}

fn set_integration(on: bool) {
    let exe = lbf_win::process::current_exe().display().to_string();
    for key in [VERB_FILES, VERB_DIRS] {
        if on {
            if let Ok(k) = RegKey::create(HKEY_CURRENT_USER, key) {
                let _ = k.set_string("MUIVerb", &tr("verb"));
                let _ = k.set_string("Icon", &format!("\"{exe}\",0"));
            }
            if let Ok(k) = RegKey::create(HKEY_CURRENT_USER, &format!(r"{key}\command")) {
                let _ = k.set_string("", &format!("\"{exe}\" \"%1\""));
            }
        } else {
            let _ = lbf_win::registry::delete_tree(HKEY_CURRENT_USER, key);
        }
    }
}

/// The day a file was last changed, in local time as Explorer shows it: (Gregorian, Solar Hijri).
fn file_date(p: &std::path::Path) -> (String, String) {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let Ok(t) = std::fs::metadata(p).map(|m| m.last_write_time()) else { return Default::default() };
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: plain conversions between structures of ours.
    if unsafe { FileTimeToSystemTime(&ft, &mut utc).and_then(|_| SystemTimeToTzSpecificLocalTime(None, &utc, &mut local)) }.is_err() {
        return Default::default();
    }
    let g = lbf_calendar::Date::new(local.wYear as i64, local.wMonth as u32, local.wDay as u32);
    let j = lbf_calendar::jdn_to_jalali(lbf_calendar::gregorian_to_jdn(g));
    (format!("{}-{:02}-{:02}", g.year, g.month, g.day), format!("{}-{:02}-{:02}", j.year, j.month, j.day))
}

impl App {
    fn ui(&self) -> &Ui {
        self.ui.as_ref().expect("created")
    }

    fn edit(&self, id: u16) -> String {
        self.ui().edits.iter().find(|(i, _, _)| *i == id).map(|(_, _, e)| e.text()).unwrap_or_default()
    }

    fn check(&self, id: u16) -> bool {
        self.ui().checks.iter().find(|(i, _)| *i == id).is_some_and(|(_, c)| c.checked())
    }

    fn read_rules(&mut self) {
        let n = |s: String, d: i64| lbf_text::digits::to_ascii(s.trim()).parse::<i64>().unwrap_or(d);
        let r = Rules {
            find: self.edit(E_FIND),
            replace: self.edit(E_REPLACE),
            regex: self.check(C_REGEX),
            match_case: self.check(C_CASE),
            remove_first: n(self.edit(E_RM_FIRST), 0).max(0) as usize,
            remove_last: n(self.edit(E_RM_LAST), 0).max(0) as usize,
            trim: self.check(C_TRIM),
            case: self.rules.case,
            prefix: self.edit(E_PREFIX),
            suffix: self.edit(E_SUFFIX),
            number: self.check(C_NUMBER),
            start: n(self.edit(E_START), 1),
            step: n(self.edit(E_STEP), 1),
            digits: n(self.edit(E_DIGITS), 2).clamp(1, 9) as usize,
            number_suffix: self.check(C_NUM_END),
            separator: self.edit(E_SEP),
            new_ext: self.edit(E_EXT),
            ext_lower: self.check(C_EXT_LOWER),
            translit: self.check(C_TRANSLIT),
        };
        self.rules = r;
        let _ = cfg::save(&self.paths.settings_file(), &self.rules);
    }

    fn tokens_needed(&self) -> bool {
        let t = format!("{}{}", self.rules.prefix, self.rules.suffix);
        ["{date", "{taken}", "{size}", "{w}", "{h}"].iter().any(|k| t.contains(k))
    }

    fn preview(&mut self) {
        self.read_rules();
        let re = if self.rules.regex && !self.rules.find.is_empty() {
            match regex_lite::RegexBuilder::new(&self.rules.find).case_insensitive(!self.rules.match_case).build() {
                Ok(r) => Some(r),
                Err(_) => {
                    self.ui().status.set_text(&tr("bad-regex"));
                    self.ui().status.set_color(Some(TextColor::Bad));
                    // The list still shows names from before: they must not be applied.
                    self.ui().apply.enable(false);
                    self.valid = false;
                    return;
                }
            }
        } else {
            None
        };
        if self.tokens_needed() {
            for it in &self.items {
                self.meta.entry(it.path.clone()).or_insert_with(|| {
                    let (d, j) = file_date(&it.path);
                    let (w, h, taken) = lbf_imaging::info(&it.path).unwrap_or((0, 0, None));
                    let taken = taken.map(|t| t.get(..10).unwrap_or("").replace(':', "-")).unwrap_or_default();
                    (d, j, taken, w, h)
                });
            }
        }
        self.valid = true;
        let rules = self.rules.clone();
        // Folders have no extension to change.
        let folder_rules = Rules { new_ext: String::new(), ext_lower: false, ..rules.clone() };
        for (i, it) in self.items.iter_mut().enumerate() {
            let name = it.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let is_dir = it.is_dir;
            let (stem, ext) = match name.rsplit_once('.') {
                Some((s, e)) if !is_dir && !s.is_empty() => (s.to_string(), e.to_string()),
                _ => (name.clone(), String::new()),
            };
            let meta = self.meta.get(&it.path).cloned();
            let parent = it.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let token = |k: &str| -> String {
                match (k, &meta) {
                    ("{date}", Some(m)) => m.0.clone(),
                    ("{date:jalali}", Some(m)) => m.1.clone(),
                    ("{taken}", Some(m)) => {
                        if m.2.is_empty() {
                            m.0.clone()
                        } else {
                            m.2.clone()
                        }
                    }
                    ("{w}", Some(m)) if m.3 > 0 => m.3.to_string(),
                    ("{h}", Some(m)) if m.4 > 0 => m.4.to_string(),
                    ("{size}", Some(m)) if m.3 > 0 => format!("{}x{}", m.3, m.4),
                    ("{parent}", _) => parent.clone(),
                    _ => String::new(),
                }
            };
            it.new_name = rules::new_name(&stem, &ext, i, if is_dir { &folder_rules } else { &rules }, re.as_ref(), &token);
            it.status = match rules::validate(&it.new_name) {
                Some(why) => Status::Invalid(why),
                None if it.new_name == name => Status::Unchanged,
                None => Status::Ok,
            };
        }
        let lower = |p: &std::path::Path| p.display().to_string().to_lowercase();
        let moves: Vec<(String, String, bool)> =
            self.items.iter().map(|i| (lower(&i.path), lower(&i.path.with_file_name(&i.new_name)), i.status == Status::Ok)).collect();
        // What is in the folders, read once and remembered: asking the disk for every name made typing slow. Should
        // something appear meanwhile, renaming still never overwrites it.
        for it in &self.items {
            if let Some(d) = it.path.parent()
                && !self.folders.contains_key(d)
            {
                let names = std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect()).unwrap_or_default();
                self.folders.insert(d.to_path_buf(), names);
            }
        }
        let taken = |i: usize| {
            let it = &self.items[i];
            it.path.parent().and_then(|d| self.folders.get(d)).is_some_and(|names| names.contains(&it.new_name.to_lowercase()))
        };
        let clash = rules::conflicts(&moves, &taken);
        for (it, c) in self.items.iter_mut().zip(clash) {
            if c {
                it.status = Status::Conflict;
            }
        }
        self.fill();
    }

    /// The list asks for the cells it shows; with thousands of files, filling it took longer than everything else.
    fn cell(&self, row: usize, col: i32) -> String {
        let Some(it) = self.items.get(row) else { return String::new() };
        match col {
            0 => lbf_i18n::ltr(&it.path.file_name().unwrap_or_default().to_string_lossy()),
            1 => lbf_i18n::ltr(&it.new_name),
            2 => match &it.status {
                Status::Ok => tr("st-ok"),
                Status::Unchanged => tr("st-same"),
                Status::Conflict => tr("st-conflict"),
                Status::Invalid(why) => tr(why),
            },
            _ => lbf_i18n::ltr(&it.path.parent().map(|p| p.display().to_string()).unwrap_or_default()),
        }
    }

    fn fill(&self) {
        let ui = self.ui();
        let ok = self.items.iter().filter(|i| i.status == Status::Ok).count();
        let bad = self.items.iter().filter(|i| matches!(i.status, Status::Conflict | Status::Invalid(_))).count();
        ui.list.set_item_count(self.items.len());
        // SAFETY: repaints our own list: the count may be the same while the names are not.
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(ui.list.ctl().0), None, false);
        }
        ui.status.set_text(&tr_args("summary", &[("total", Arg::Str(num(self.items.len()))), ("ok", Arg::Str(num(ok))), ("bad", Arg::Str(num(bad)))]));
        ui.status.set_color(if bad > 0 { Some(TextColor::Bad) } else { Some(TextColor::Muted) });
        ui.apply.enable(ok > 0);
        ui.undo.enable(self.paths.data_dir.join("undo.toml").exists());
    }

    fn add(&mut self, paths: Vec<PathBuf>) {
        self.folders.clear();
        let have: HashSet<PathBuf> = self.items.iter().map(|i| i.path.clone()).collect();
        for p in paths {
            if p.exists() && !have.contains(&p) {
                let is_dir = p.is_dir();
                self.items.push(Item { path: p, is_dir, new_name: String::new(), status: Status::Unchanged });
            }
        }
        self.items.sort_by(|a, b| lbf_text::natural_cmp(&a.path.display().to_string(), &b.path.display().to_string()));
        self.preview();
    }

    fn apply(&mut self, w: Win) {
        if !self.valid {
            return;
        }
        let pairs: Vec<(PathBuf, PathBuf)> =
            self.items.iter().filter(|i| i.status == Status::Ok).map(|i| (i.path.clone(), i.path.with_file_name(&i.new_name))).collect();
        if pairs.is_empty() || !dialogs::ask_yes_no(Some(w.hwnd), &tr_args("confirm", &counted(pairs.len())), &tr("app-title")) {
            return;
        }
        busy_cursor();
        let (journal, errors) = apply::rename_all(&pairs, Order::DeepestFirst, Some(&self.pending_file()));
        if !journal.done.is_empty() {
            apply::keep_journal(&self.paths.data_dir.join("undo.toml"), &journal);
        }
        // Follow the renamed files so further rules apply to the new names.
        for it in &mut self.items {
            it.path = apply::relocate(&it.path, &journal);
        }
        self.meta.clear();
        self.folders.clear();
        self.preview();
        let msg = if errors.is_empty() {
            tr_args("done", &counted(journal.done.len()))
        } else {
            let first = errors.iter().take(5).map(|(p, e)| format!("{}: {e}", p.display())).collect::<Vec<_>>().join("\n");
            let mut args = counted(journal.done.len()).to_vec();
            args.push(("errors", Arg::Str(num(errors.len()))));
            format!("{}\n\n{first}", tr_args("done-errors", &args))
        };
        let ui = self.ui();
        ui.status.set_text(msg.lines().next().unwrap_or(""));
        if !errors.is_empty() {
            dialogs::message(Some(w.hwnd), &msg, &tr("app-title"), Icon::Warning);
        }
    }

    fn pending_file(&self) -> PathBuf {
        self.paths.data_dir.join("pending.toml")
    }

    fn undo(&mut self, w: Win) {
        let file = self.paths.data_dir.join("undo.toml");
        let j: Journal = cfg::load(&file);
        if j.done.is_empty() {
            return;
        }
        busy_cursor();
        let (back, errors) = apply::undo(&j, Some(&self.pending_file()));
        let _ = std::fs::remove_file(&file);
        for it in &mut self.items {
            it.path = apply::relocate(&it.path, &back);
        }
        self.meta.clear();
        self.folders.clear();
        self.preview();
        self.ui().status.set_text(&tr_args("undone", &counted(back.done.len())));
        if !errors.is_empty() {
            dialogs::message(Some(w.hwnd), &tr_args("undo-errors", &[("count", Arg::Str(num(errors.len())))]), &tr("app-title"), Icon::Warning);
        }
    }
}

impl Handler for App {
    fn on_create(&mut self, w: Win) {
        let r = self.rules.clone();
        let e = |id: u16, label: &str, val: String, cue: &str| {
            let l = Ctl::label(w, id + 40, &tr(label));
            let c = Ctl::edit(w, id, &val, EditOpts::default());
            c.set_ltr();
            if !cue.is_empty() {
                c.set_cue(cue);
            }
            (id, l, c)
        };
        let edits = vec![
            e(E_FIND, "find", r.find.clone(), ""),
            e(E_REPLACE, "replace", r.replace.clone(), ""),
            e(E_PREFIX, "prefix", r.prefix.clone(), "{date} "),
            e(E_SUFFIX, "suffix", r.suffix.clone(), " ({w}x{h})"),
            e(E_START, "start", r.start.to_string(), ""),
            e(E_STEP, "step", r.step.to_string(), ""),
            e(E_DIGITS, "digits", r.digits.to_string(), ""),
            e(E_SEP, "separator", r.separator.clone(), ""),
            e(E_RM_FIRST, "remove-first", if r.remove_first > 0 { r.remove_first.to_string() } else { String::new() }, "0"),
            e(E_RM_LAST, "remove-last", if r.remove_last > 0 { r.remove_last.to_string() } else { String::new() }, "0"),
            e(E_EXT, "new-ext", r.new_ext.clone(), "jpg"),
        ];
        let c = |id: u16, k: &str, v: bool| (id, Ctl::checkbox(w, id, &tr(k), v));
        let checks = vec![
            c(C_REGEX, "regex", r.regex),
            c(C_CASE, "match-case", r.match_case),
            c(C_TRANSLIT, "translit", r.translit),
            c(C_NUMBER, "numbers", r.number),
            c(C_NUM_END, "number-end", r.number_suffix),
            c(C_TRIM, "trim", r.trim),
            c(C_EXT_LOWER, "ext-lower", r.ext_lower),
        ];
        let list = ListView::create_virtual(w, ID_LIST);
        list.set_columns(&[
            (tr("col-old"), w.s(260), Align::Start),
            (tr("col-new"), w.s(300), Align::Start),
            (tr("col-status"), w.s(130), Align::Start),
            (tr("col-folder"), w.s(260), Align::Start),
        ]);
        let status = Ctl::label(w, ID_STATUS, "");
        let hint = Ctl::label(w, ID_HINT, &tr("hint"));
        hint.set_color(Some(TextColor::Muted));
        self.ui = Some(Ui {
            add: Ctl::button(w, ID_ADD, &tr("add-files")),
            add_folder: Ctl::button(w, ID_ADD_FOLDER, &tr("add-folder")),
            clear: Ctl::button(w, ID_CLEAR, &tr("clear")),
            undo: Ctl::button(w, ID_UNDO, &tr("undo")),
            apply: Ctl::default_button(w, ID_APPLY, &tr("apply")),
            edits,
            checks,
            case: Ctl::button(w, ID_CASE, ""),
            list,
            status,
            hint,
            integrate: Ctl::checkbox(w, ID_INTEGRATE, &tr("integrate"), integrated()),
        });
        self.ui().case.set_text(&format!("{} ▾", tr(case_key(self.rules.case))));
        let args = std::mem::take(&mut self.start_args);
        // A batch cut off last time (power failure): put the names back before anything else.
        let repaired = apply::recover(&self.pending_file());
        self.add(args.iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect());
        if repaired > 0 {
            self.ui().status.set_text(&tr_args("repaired", &counted(repaired)));
        }
    }

    fn layout(&mut self, w: Win, client: Rect) {
        let Some(ui) = &self.ui else { return };
        let mut f = Flow::new(client, w.dpi(), 12, 8);
        let lh = f.line_h();
        for b in [&ui.add, &ui.add_folder, &ui.clear, &ui.undo] {
            f.place_auto(b);
        }
        let aw = ui.apply.preferred_width() + f.s(32);
        f.x = f.right - aw;
        f.place(&ui.apply, aw, lh);
        f.newline();
        let get = |id: u16| ui.edits.iter().find(|(i, _, _)| *i == id).expect("edit");
        let chk = |id: u16| ui.checks.iter().find(|(i, _)| *i == id).map(|(_, c)| *c).expect("check");
        let field = |f: &mut Flow, id: u16, ew: i32| {
            let (_, l, e) = get(id);
            let lw = l.preferred_width() + f.s(6);
            f.place(l, lw, lh);
            f.place_edit(e, ew);
        };
        let wide = f.s(200);
        let small = f.s(50);
        let (mid, ext_w) = (f.s(150), f.s(70));
        let place_chk = |f: &mut Flow, c: Ctl| {
            let cw = c.preferred_width() + f.s(8);
            f.place(&c, cw, lh);
        };
        // Row 1: find/replace.
        field(&mut f, E_FIND, wide);
        field(&mut f, E_REPLACE, wide);
        place_chk(&mut f, chk(C_REGEX));
        place_chk(&mut f, chk(C_CASE));
        place_chk(&mut f, chk(C_TRANSLIT));
        f.newline();
        // Row 2: prefix/suffix, case, remove, trim.
        field(&mut f, E_PREFIX, mid);
        field(&mut f, E_SUFFIX, mid);
        f.place_auto(&ui.case);
        field(&mut f, E_RM_FIRST, small);
        field(&mut f, E_RM_LAST, small);
        place_chk(&mut f, chk(C_TRIM));
        f.newline();
        // Row 3: numbering, extension.
        place_chk(&mut f, chk(C_NUMBER));
        field(&mut f, E_START, small);
        field(&mut f, E_STEP, small);
        field(&mut f, E_DIGITS, small);
        field(&mut f, E_SEP, small);
        place_chk(&mut f, chk(C_NUM_END));
        field(&mut f, E_EXT, ext_w);
        place_chk(&mut f, chk(C_EXT_LOWER));
        f.newline();
        f.place_fill(&ui.hint, lh);
        f.newline();
        let h = client.h - f.y - (lh + f.gap) * 2 - f.s(12);
        f.place_fill(&ui.list.ctl(), h.max(f.s(80)));
        f.newline();
        f.place_fill(&ui.status, lh);
        f.newline();
        f.place_fill(&ui.integrate, lh);
    }

    fn on_command(&mut self, w: Win, id: u16, code: u16) {
        match id {
            ID_ADD => {
                let files = dialogs::open_files(Some(w.hwnd), &tr("add-files"), &[], true);
                self.add(files);
            }
            ID_ADD_FOLDER => {
                if let Some(d) = dialogs::pick_folder(Some(w.hwnd), &tr("add-folder")) {
                    let files: Vec<PathBuf> =
                        std::fs::read_dir(&d).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect()).unwrap_or_default();
                    self.add(files);
                }
            }
            ID_CLEAR => {
                self.items.clear();
                self.meta.clear();
                self.preview();
            }
            ID_UNDO => self.undo(w),
            ID_APPLY | 1 => self.apply(w),
            ID_CASE => {
                let all = [Case::Keep, Case::Lower, Case::Upper, Case::Title, Case::Sentence];
                let items: Vec<Option<(u16, String)>> = all.iter().enumerate().map(|(i, c)| Some((900 + i as u16, tr(case_key(*c))))).collect();
                let refs: Vec<tray::MenuItem> = items.iter().map(|i| i.as_ref().map(|(id, s)| (*id, s.as_str()))).collect();
                if let Some(c) = tray::popup_menu(w.hwnd, &refs) {
                    self.rules.case = all[(c - 900) as usize];
                    self.ui().case.set_text(&format!("{} ▾", tr(case_key(self.rules.case))));
                    self.preview();
                }
            }
            ID_INTEGRATE => set_integration(self.ui().integrate.checked()),
            id if (E_FIND..=E_EXT).contains(&id) && code == EN_CHANGE as u16 => self.preview(),
            id if (C_REGEX..=C_EXT_LOWER).contains(&id) => self.preview(),
            _ => {}
        }
    }

    fn on_notify(&mut self, _w: Win, nm: &NMHDR, lparam: LPARAM) -> Option<LRESULT> {
        if nm.idFrom != ID_LIST as usize {
            return None;
        }
        match nm.code {
            LVN_GETDISPINFOW => {
                ListView::fill_dispinfo(lparam, |r, c| self.cell(r, c));
                Some(LRESULT(0))
            }
            NM_CUSTOMDRAW => {
                // SAFETY: NM_CUSTOMDRAW from a list view carries NMLVCUSTOMDRAW.
                let cd = unsafe { &mut *(lparam.0 as *mut NMLVCUSTOMDRAW) };
                Some(LRESULT(match cd.nmcd.dwDrawStage {
                    CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW as isize,
                    CDDS_ITEMPREPAINT => {
                        cd.clrText = lbf_ui::theme::color(match self.items.get(cd.nmcd.dwItemSpec).map(|i| &i.status) {
                            Some(Status::Unchanged) => TextColor::Muted,
                            Some(Status::Conflict | Status::Invalid(_)) => TextColor::Bad,
                            _ => TextColor::Normal,
                        });
                        CDRF_NEWFONT as isize
                    }
                    _ => CDRF_DODEFAULT as isize,
                }))
            }
            _ => None,
        }
    }

    fn on_drop_files(&mut self, _w: Win, files: Vec<PathBuf>) {
        self.add(files);
    }

    fn on_forwarded_args(&mut self, w: Win, args: Vec<String>) {
        self.pending.extend(args.iter().filter(|a| !a.starts_with("--")).map(PathBuf::from));
        w.set_timer(TIMER_BATCH, 300);
    }

    fn on_timer(&mut self, w: Win, id: usize) {
        if id == TIMER_BATCH {
            w.kill_timer(id);
            let p = std::mem::take(&mut self.pending);
            self.add(p);
            w.activate();
        }
    }
}

/// A count for a text with a singular: `n` chooses the form, `count` is shown.
fn counted(n: usize) -> [(&'static str, Arg); 2] {
    [("n", Arg::from(n)), ("count", Arg::Str(num(n)))]
}

/// Thousands of files take a few seconds; Windows puts the usual pointer back with the next mouse move.
fn busy_cursor() {
    use windows::Win32::UI::WindowsAndMessaging::{IDC_WAIT, LoadCursorW, SetCursor};
    // SAFETY: a system cursor.
    unsafe {
        if let Ok(c) = LoadCursorW(None, IDC_WAIT) {
            SetCursor(Some(c));
        }
    }
}

fn case_key(c: Case) -> &'static str {
    match c {
        Case::Keep => "case-keep",
        Case::Lower => "case-lower",
        Case::Upper => "case-upper",
        Case::Title => "case-title",
        Case::Sentence => "case-sentence",
    }
}
