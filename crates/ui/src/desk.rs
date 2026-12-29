//! What the window knows, and everything that can be done in it.

use crate::icons::{self, Icon};
use crate::theme::*;
use crate::widgets::{button, fitted, galley, icon_button, named, strip, switch, switch_width, write};
use crate::work::{Ask, Folder, Tell, Worker};
use crate::{changes, contents, files, start};
use blendweigh_engine::advice::{self, Tip};
use blendweigh_engine::diff::{Change, What, compare};
use blendweigh_engine::kinds::{GROUPS, Group};
use blendweigh_engine::source::STOPPED;
use blendweigh_engine::text::{self, many, size};
use blendweigh_engine::{Found, Input, Report};
use egui::{Align, ColorImage, Context, Key, Modifiers, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Contents,
    Compare,
    Folder,
}

const VIEWS: [(View, &str); 3] = [(View::Contents, "Contents"), (View::Compare, "Compare"), (View::Folder, "Folder")];

/// Shows only some of the items
#[derive(Clone, PartialEq, Debug)]
pub enum Only {
    Spare,
    Packed,
    Copies,
    Missing,
    /// Those that a tip is about, with a name for them
    These(Vec<usize>, String),
}

impl Only {
    pub fn name(&self) -> &str {
        match self {
            Only::Spare => "Not needed by a scene",
            Only::Packed => "Packed files",
            Only::Copies => "Exact copies",
            Only::Missing => "With missing files",
            Only::These(_, n) => n,
        }
    }

    pub fn fits(&self, r: &Report, n: usize) -> bool {
        let i = &r.items[n];
        match self {
            Only::Spare => i.is_spare(),
            Only::Packed => !i.packed.is_empty(),
            Only::Copies => i.copy_of.is_some(),
            Only::Missing => i.links.iter().any(|l| l.found == Found::Missing),
            Only::These(v, _) => v.contains(&n),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    Type,
    Name,
    Size,
}

/// A file that was read, with what the window worked out from it
pub struct Ready {
    pub report: Report,
    pub groups: [(u64, usize); GROUPS.len()],
    pub by_size: Vec<usize>,
    pub tips: Vec<Tip>,
    pub spare: (u64, usize),
    pub packed: (u64, usize),
    pub copies: (u64, usize),
    pub missing: usize,
}

impl Ready {
    fn new(report: Report) -> Self {
        let mut groups = [(0, 0); GROUPS.len()];
        for i in &report.items {
            let g = &mut groups[GROUPS.iter().position(|g| *g == i.kind.group()).unwrap_or(GROUPS.len() - 1)];
            *g = (g.0 + i.bytes, g.1 + 1);
        }
        let sum = |o: Only| (0..report.items.len()).filter(|i| o.fits(&report, *i)).fold((0, 0), |s, i| (s.0 + report.items[i].bytes, s.1 + 1));
        Self {
            groups,
            by_size: report.by_size(),
            tips: advice::for_file(&report),
            spare: sum(Only::Spare),
            packed: sum(Only::Packed),
            copies: sum(Only::Copies),
            missing: report.missing().count(),
            report,
        }
    }
}

pub enum Picture {
    Asked,
    There(TextureHandle),
    Not(String),
}

/// An open file
pub struct Doc {
    pub id: u64,
    pub path: PathBuf,
    pub input: Input,
    pub state: Option<Result<Arc<Ready>, String>>,
    pub preview: Option<TextureHandle>,
    pub picture: Option<(usize, Picture)>,
    pub measured: Option<u64>,
    pub chosen: Option<usize>,
    /// The item whose parts are on the map
    pub inside: Option<usize>,
    pub group: Option<Group>,
    pub only: Option<Only>,
    pub search: String,
    pub sort: (By, bool),
    /// The items that fit, in the order of the list. Made again when it is empty and `stale`.
    pub shown: Vec<usize>,
    stale: bool,
    /// Sizes before the file was read again
    before: Option<[u64; 2]>,
}

impl Doc {
    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(|| self.path.display().to_string(), |n| n.to_string_lossy().into_owned())
    }

    pub fn ready(&self) -> Option<Arc<Ready>> {
        self.state.as_ref()?.as_ref().ok().cloned()
    }

    /// Has to be called when anything changes that says which items are shown.
    pub fn sift(&mut self) {
        self.stale = true;
        self.inside = None;
    }

    pub fn is_sifted(&self) -> bool {
        self.group.is_some() || self.only.is_some() || !self.search.is_empty()
    }

    pub fn show_all(&mut self) {
        (self.group, self.only, self.search) = (None, None, String::new());
        self.sift();
    }

    fn fresh(&mut self) {
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let Some(ready) = self.ready() else { return };
        let r = &ready.report;
        let text = self.search.trim().to_lowercase();
        let fits = |n: &usize| {
            let i = &r.items[*n];
            self.group.is_none_or(|g| i.kind.group() == g)
                && self.only.as_ref().is_none_or(|o| o.fits(r, *n))
                && (text.is_empty() || i.name.to_lowercase().contains(&text) || i.kind.name().to_lowercase().contains(&text))
        };
        let mut v: Vec<usize> = ready.by_size.iter().copied().filter(fits).collect();
        match self.sort.0 {
            By::Size => {}
            By::Name => v.sort_by_cached_key(|i| r.items[*i].name.to_lowercase()),
            By::Type => v.sort_by_cached_key(|i| r.items[*i].kind.name()),
        }
        if self.sort.1 {
            v.reverse();
        }
        self.shown = v;
        if self.chosen.is_some_and(|c| !self.shown.contains(&c)) {
            self.chosen = None;
        }
    }

    /// Chooses an item, and shows all again if it was left out.
    pub fn choose(&mut self, n: usize) {
        if !self.shown.contains(&n) {
            self.show_all();
            self.fresh();
        }
        self.chosen = Some(n);
        if self.inside.is_some() {
            self.inside = Some(n);
        }
    }
}

/// Two open files side by side
#[derive(Default)]
pub struct Compared {
    pub ids: [u64; 2],
    pub all: Vec<Change>,
    pub what: Option<What>,
    pub chosen: Option<usize>,
    pub search: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Bad,
}

pub struct Desk {
    pub ctx: Context,
    pub worker: Worker,
    pub view: View,
    pub docs: Vec<Doc>,
    /// Id of the file that is shown
    pub doc: u64,
    next: u64,
    pub compared: Compared,
    pub folder: Option<Folder>,
    pub folder_row: Option<usize>,
    pub message: Option<(Tone, String)>,
    /// Whether dialogs of the system may open
    pub dialogs: bool,
}

const EXAMPLE: [(&str, &[u8]); 2] =
    [("island.blend", include_bytes!("../assets/island.blend")), ("island-smaller.blend", include_bytes!("../assets/island-smaller.blend"))];

pub fn is_blend(p: &Path) -> bool {
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    name.rsplit_once(".blend").is_some_and(|(_, n)| n.bytes().all(|c| c.is_ascii_digit()))
}

impl Desk {
    pub fn new(ctx: &Context) -> Self {
        Self {
            ctx: ctx.clone(),
            worker: Worker::new(ctx),
            view: View::Contents,
            docs: Vec::new(),
            doc: 0,
            next: 1,
            compared: Compared::default(),
            folder: None,
            folder_row: None,
            message: None,
            dialogs: true,
        }
    }

    pub fn tell(&mut self, tone: Tone, text: impl Into<String>) {
        self.message = Some((tone, text.into()));
    }

    pub fn resting(&self) -> bool {
        self.worker.jobs.is_empty()
    }

    pub fn current(&mut self) -> Option<&mut Doc> {
        self.docs.iter_mut().find(|d| d.id == self.doc)
    }

    fn texture(&self, name: &str, picture: ColorImage) -> TextureHandle {
        self.ctx.load_texture(name, picture, TextureOptions::LINEAR)
    }

    // ---- files

    /// Files and folders that were dropped, chosen or given on the command line
    pub fn add(&mut self, paths: &[PathBuf]) {
        let mut refused = Vec::new();
        for p in paths {
            if p.is_dir() {
                self.open_folder(p.clone());
            } else if is_blend(p) {
                let p = std::path::absolute(p).unwrap_or_else(|_| p.clone());
                self.open(p.clone(), Input::Path(p));
            } else {
                refused.push(p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned());
            }
        }
        if !refused.is_empty() {
            self.tell(Tone::Bad, format!("Not a .blend file: {}", refused.join(", ")));
        }
    }

    fn open(&mut self, path: PathBuf, input: Input) {
        self.view = View::Contents;
        self.message = None;
        if let Some(id) = self.docs.iter().find(|d| d.path == path).map(|d| d.id) {
            self.doc = id;
            return self.again();
        }
        let id = self.next;
        self.next += 1;
        self.docs.push(Doc {
            id,
            path: path.clone(),
            input: input.clone(),
            state: None,
            preview: None,
            picture: None,
            measured: None,
            chosen: None,
            inside: None,
            group: None,
            only: None,
            search: String::new(),
            sort: (By::Size, false),
            shown: Vec::new(),
            stale: true,
            before: None,
        });
        self.doc = id;
        self.worker.ask(Ask::Open(id, path, input));
    }

    /// Reads the file that is shown again.
    pub fn again(&mut self) {
        if self.view == View::Folder {
            if let Some(p) = self.folder.as_ref().map(|f| f.path.clone()) {
                self.open_folder(p);
            }
            return;
        }
        let Some(d) = self.current() else { return };
        d.before = d.ready().map(|r| [r.report.on_disk, r.report.inside]);
        let ask = Ask::Open(d.id, d.path.clone(), d.input.clone());
        self.message = None;
        self.worker.ask(ask);
    }

    pub fn open_folder(&mut self, p: PathBuf) {
        self.view = View::Folder;
        self.message = None;
        (self.folder, self.folder_row) = (None, None);
        self.worker.ask(Ask::Folder(p));
    }

    pub fn example(&mut self) {
        for (name, bytes) in EXAMPLE {
            // The path is only a name. Nothing is there, and nothing is written.
            self.open(PathBuf::from("example").join(name), Input::Bytes(bytes.into()));
        }
        self.doc = self.docs.iter().find(|d| d.path.ends_with(EXAMPLE[0].0)).map_or(self.doc, |d| d.id);
    }

    pub fn close(&mut self, id: u64) {
        let Some(at) = self.docs.iter().position(|d| d.id == id) else { return };
        self.docs.remove(at);
        if self.doc == id {
            self.doc = self.docs.get(at.min(self.docs.len().wrapping_sub(1))).map_or(0, |d| d.id);
        }
        if self.compared.ids.contains(&id) {
            self.compared = Compared::default();
        }
    }

    pub fn ask_files(&mut self) {
        if self.dialogs
            && let Some(f) = rfd::FileDialog::new().set_title("Open .blend files").add_filter("Blender files", &["blend", "blend1", "blend2"]).pick_files()
        {
            self.add(&f);
        }
    }

    pub fn ask_folder(&mut self) {
        if self.dialogs
            && let Some(f) = rfd::FileDialog::new().set_title("Check a folder with .blend files").pick_folder()
        {
            self.open_folder(f);
        }
    }

    /// Asks for a look at the packed picture of an item, once.
    pub fn want_picture(&mut self, n: usize) {
        let Some(d) = self.current() else { return };
        if d.picture.as_ref().is_some_and(|p| p.0 == n) {
            return;
        }
        let Some(p) = d.ready().and_then(|r| r.report.items[n].packed.first().cloned()) else { return };
        if !["PNG", "JPEG", "WebP", "TGA"].contains(&p.media.format) {
            return;
        }
        d.picture = Some((n, Picture::Asked));
        let ask = Ask::Picture(d.id, n, d.input.clone(), p.at, p.bytes);
        self.worker.ask(ask);
    }

    pub fn measure(&mut self) {
        if let Some(d) = self.current() {
            let ask = Ask::Measure(d.id, d.path.clone());
            self.worker.ask(ask);
        }
    }

    // ---- comparing

    pub fn compare(&mut self, ids: [u64; 2]) {
        let get = |id| self.docs.iter().find(|d| d.id == id).and_then(Doc::ready);
        let (search, what) = (std::mem::take(&mut self.compared.search), self.compared.what);
        self.compared = Compared { ids, search, what, ..Compared::default() };
        if let (Some(a), Some(b)) = (get(ids[0]), get(ids[1])) {
            self.compared.all = compare(&a.report, &b.report);
        }
    }

    /// Two files that can be compared, if nothing was chosen yet
    fn first_pair(&mut self) {
        let ready: Vec<u64> = self.docs.iter().filter(|d| d.ready().is_some()).map(|d| d.id).collect();
        if self.compared.ids[0] == 0 && ready.len() > 1 {
            self.compare([ready[ready.len() - 2], ready[ready.len() - 1]]);
        }
    }

    // ---- every frame

    fn hear(&mut self) {
        while let Some(t) = self.worker.hear() {
            match t {
                Tell::Open(id, r) => {
                    let r = match r {
                        Err(e) if e == STOPPED && self.docs.iter().any(|d| d.id == id && d.state.is_some()) => continue,
                        Err(e) if e == STOPPED => {
                            self.close(id);
                            continue;
                        }
                        r => r.map(|r| Arc::new(Ready::new(r))),
                    };
                    let picture = r.as_ref().ok().and_then(|r| r.report.preview.as_ref()).map(|p| {
                        let size = p.size.map(|v| v as usize);
                        self.texture("preview", ColorImage::from_rgba_unmultiplied(size, &p.rgba))
                    });
                    let mut said = None;
                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == id) {
                        if let (Some(b), Ok(r)) = (d.before.take(), &r) {
                            let (x, y) = (text::change(b[0], r.report.on_disk), text::change(b[1], r.report.inside));
                            said = Some(format!("Read again. On disk {x}, before compression {y}"));
                        }
                        (d.preview, d.picture, d.measured, d.inside, d.chosen) = (picture, None, None, None, None);
                        d.state = Some(r);
                        d.stale = true;
                        if matches!(d.only, Some(Only::These(..))) {
                            d.only = None;
                        }
                    }
                    if let Some(s) = said {
                        self.tell(Tone::Good, s);
                    }
                    if self.compared.ids.contains(&id) {
                        self.compare(self.compared.ids);
                    }
                }
                Tell::Folder(Ok(f)) => self.folder = Some(f),
                Tell::Folder(Err(e)) => self.tell(Tone::Bad, if e == STOPPED { "Stopped.".into() } else { e }),
                Tell::Picture(id, n, p) => {
                    let p = match p {
                        Ok(p) => Picture::There(self.texture("packed", p)),
                        Err(e) => Picture::Not(e),
                    };
                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == id && d.picture.as_ref().is_some_and(|p| p.0 == n)) {
                        d.picture = Some((n, p));
                    }
                }
                Tell::Measure(id, Ok(v)) => {
                    if let Some(d) = self.docs.iter_mut().find(|d| d.id == id) {
                        d.measured = Some(v);
                    }
                }
                Tell::Measure(_, Err(e)) => self.tell(Tone::Bad, e),
            }
        }
    }

    pub fn tick(&mut self, ctx: &Context) {
        self.hear();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add(&dropped);
        }
        if !self.worker.jobs.is_empty() {
            // For the progress
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
        self.keys(ctx);
        self.first_pair();
        if let Some(d) = self.current() {
            d.fresh();
        }
    }

    fn keys(&mut self, ctx: &Context) {
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::COMMAND, Key::O) {
            self.ask_files();
        }
        if hit(Modifiers::COMMAND, Key::W) && self.view == View::Contents {
            self.close(self.doc);
        }
        if hit(Modifiers::COMMAND, Key::F) {
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique("search")));
        }
        if hit(Modifiers::NONE, Key::F5) {
            self.again();
        }
        for (k, v) in [(Key::Num1, View::Contents), (Key::Num2, View::Compare), (Key::Num3, View::Folder)] {
            if hit(Modifiers::COMMAND, k) {
                self.view = v;
            }
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if hit(Modifiers::NONE, Key::Escape) || hit(Modifiers::NONE, Key::Backspace) {
            self.up();
        }
        let step = hit(Modifiers::NONE, Key::ArrowDown) as i64 - hit(Modifiers::NONE, Key::ArrowUp) as i64
            + 15 * (hit(Modifiers::NONE, Key::PageDown) as i64 - hit(Modifiers::NONE, Key::PageUp) as i64);
        let open = hit(Modifiers::NONE, Key::Enter) && ctx.memory(|m| m.focused().is_none());
        let moved = |at: Option<usize>, n: usize| match (at, n) {
            (_, 0) => None,
            (None, _) => Some(0),
            (Some(a), n) => Some((a as i64 + step).clamp(0, n as i64 - 1) as usize),
        };
        match self.view {
            View::Contents => {
                if let Some(d) = self.current() {
                    if step != 0 {
                        let at = d.chosen.and_then(|c| d.shown.iter().position(|i| *i == c));
                        d.chosen = moved(at, d.shown.len()).map(|i| d.shown[i]);
                    }
                    if open && d.chosen.is_some() {
                        d.inside = d.chosen;
                    }
                }
            }
            View::Compare if step != 0 => {
                let rows = changes::rows(&self.compared);
                let at = self.compared.chosen.and_then(|c| rows.iter().position(|i| *i == c));
                self.compared.chosen = moved(at, rows.len()).map(|i| rows[i]);
            }
            View::Folder => {
                if step != 0 {
                    self.folder_row = moved(self.folder_row, self.folder.as_ref().map_or(0, |f| f.files.len()));
                }
                if open {
                    self.open_row();
                }
            }
            View::Compare => {}
        }
    }

    /// One step back: out of an item, away from a choice, out of a group, away from a search
    pub fn up(&mut self) {
        if self.view != View::Contents {
            (self.compared.chosen, self.folder_row) = (None, None);
            return;
        }
        let Some(d) = self.current() else { return };
        if d.inside.take().is_some() || d.chosen.take().is_some() {
            return;
        }
        if d.group.take().is_none() && d.only.take().is_none() {
            d.search.clear();
        }
        d.sift();
    }

    /// Opens the file of the chosen row in the folder.
    pub fn open_row(&mut self) {
        let rows = self.folder.as_ref().map(files::rows).unwrap_or_default();
        if let (Some(f), Some(n)) = (&self.folder, self.folder_row.and_then(|r| rows.get(r))) {
            let p = f.files[*n].0.clone();
            self.add(&[p]);
        }
    }

    /// Commands for scripts
    pub fn run(&mut self, command: &str) -> Result<(), String> {
        match command.split_once(' ').unwrap_or((command, "")) {
            ("example", _) => self.example(),
            ("open", p) => self.add(&[p.into()]),
            ("close", _) => self.close(self.doc),
            ("only", "these") => {
                let first = self.current().and_then(|d| d.ready()).and_then(|r| r.tips.first().cloned()).ok_or("there are no tips")?;
                if let Some(d) = self.current() {
                    d.only = Some(Only::These(first.items, first.what));
                    d.sift();
                }
            }
            _ => return Err(format!("there is no command {command:?}")),
        }
        Ok(())
    }

    // ---- drawing

    pub fn show(&mut self, ui: &mut Ui) {
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, G0);
        let bar = Rect::from_min_size(all.min, vec2(all.width(), 32.0));
        self.bar(ui, bar);
        let foot = Rect::from_min_max(pos2(all.left(), all.bottom() - 22.0), all.max);
        let mut rest = Rect::from_min_max(pos2(all.left(), bar.bottom() + 1.0), pos2(all.right(), foot.top() - 1.0));
        if !self.docs.is_empty() {
            let tabs = Rect::from_min_size(rest.min, vec2(rest.width(), 24.0));
            self.tabs(ui, tabs);
            rest.min.y = tabs.bottom() + 1.0;
        }
        match self.view {
            View::Contents if self.docs.is_empty() => start::show(self, ui, rest),
            View::Contents => contents::show(self, ui, rest),
            View::Compare => changes::show(self, ui, rest),
            View::Folder => files::show(self, ui, rest),
        }
        self.foot(ui, foot);
        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            p.rect_filled(all, 0.0, egui::Color32::from_black_alpha(170));
            p.rect_stroke(all.shrink(12.0), 0.0, Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
            write(&p, all.center(), Align::Center, "Drop .blend files or a folder", big(), INK);
        }
    }

    fn bar(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0.0, G1);
        let y = r.center().y;
        icons::mark(ui.painter(), Rect::from_center_size(pos2(r.left() + 19.0, y), vec2(15.0, 15.0)));
        write(ui.painter(), pos2(r.left() + 34.0, y), Align::Min, "blendweigh", medium(), INK);
        let names = VIEWS.map(|v| v.1);
        let on = VIEWS.iter().position(|v| v.0 == self.view);
        if let Some(i) = switch(ui, "View", pos2(r.left() + 128.0, y), None, &names, on) {
            self.view = VIEWS[i].0;
        }
        let wide = switch_width(ui, &names);
        let mut x = r.right() - 8.0;
        let mut place = |ui: &Ui, label: &str| {
            let w = galley(ui.painter(), label, text(), INK).size().x + 18.0;
            x -= w + 5.0;
            Rect::from_min_size(pos2(x + 5.0, y - 10.0), vec2(w, 20.0))
        };
        let b = place(ui, "Open folder…");
        if button(ui, b, "Open folder…", true).clicked() {
            self.ask_folder();
        }
        let b = place(ui, "Open files…");
        if button(ui, b, "Open files…", true).on_hover_text("Ctrl+O").clicked() {
            self.ask_files();
        }
        if !self.docs.is_empty() || self.folder.is_some() {
            let b = place(ui, "Read again");
            if button(ui, b, "Read again", true).on_hover_text("F5. After saving in Blender").clicked() {
                self.again();
            }
        }
        let (from, to) = (r.left() + 128.0 + wide + 16.0, x - 8.0);
        let hint = "Only reads. Your files are never changed.";
        if to - from > 260.0 {
            write(ui.painter(), pos2(to, y), Align::Max, hint, text(), LOW);
        }
    }

    fn tabs(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0.0, G1);
        let room = ((r.width() - 1.0) / self.docs.len() as f32).clamp(40.0, 250.0);
        let (mut show, mut close) = (None, None);
        for (n, d) in self.docs.iter().enumerate() {
            let t = Rect::from_min_size(pos2(r.left() + n as f32 * room, r.top()), vec2(room - 1.0, r.height()));
            let on = d.id == self.doc && self.view == View::Contents;
            let a = ui.interact(t, ui.scope_id().with(("tab", d.id)), Sense::click());
            a.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, format!("File: {}", d.name())));
            let p = ui.painter();
            p.rect_filled(t, 0.0, if on { G3 } else { G2 });
            if on {
                p.rect_filled(Rect::from_min_size(t.min, vec2(t.width(), 2.0)), 0.0, ACCENT);
            }
            if a.has_focus() {
                p.rect_stroke(t, 0.0, Stroke::new(1.0, ACCENT), egui::StrokeKind::Inside);
            }
            let more = match &d.state {
                None => "…".into(),
                Some(Ok(r)) => size(r.report.on_disk),
                Some(Err(_)) => "!".into(),
            };
            let w = write(p, pos2(t.right() - 24.0, t.center().y), Align::Max, &more, mono(), LOW);
            let name = fitted(p, &d.name(), text(), t.width() - w - 42.0);
            write(p, pos2(t.left() + 9.0, t.center().y), Align::Min, &name, text(), if on || a.hovered() { INK } else { MID });
            let x = Rect::from_center_size(pos2(t.right() - 12.0, t.center().y), vec2(16.0, 16.0));
            let c = ui.interact(x, ui.scope_id().with(("close", d.id)), Sense::click());
            named(&c, &format!("Close {}", d.name()));
            if c.hovered() {
                ui.painter().rect_filled(x, 0.0, G4);
            }
            icons::draw(ui.painter(), x.center(), 8.0, 2.0, Icon::No, if c.hovered() || c.has_focus() { INK } else { LOW });
            if c.clicked() || a.clicked_by(egui::PointerButton::Middle) {
                close = Some(d.id);
            } else if a.clicked() {
                show = Some(d.id);
            }
            a.on_hover_text(d.path.display().to_string());
        }
        if let Some(id) = show {
            (self.doc, self.view) = (id, View::Contents);
        }
        if let Some(id) = close {
            self.close(id);
        }
    }

    fn foot(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0.0, G1);
        let y = r.center().y;
        if let Some((word, w)) = self.worker.jobs.first() {
            let (done, total) = (w.done.load(Relaxed) as f32, w.total.load(Relaxed) as f32);
            let more = if self.worker.jobs.len() > 1 { format!("  and {} more", self.worker.jobs.len() - 1) } else { String::new() };
            let line = Rect::from_min_size(pos2(r.left() + 9.0, y - 2.0), vec2(180.0, 4.0));
            let p = ui.painter();
            p.rect_filled(line, 0.0, G4);
            if total > 0.0 {
                p.rect_filled(Rect::from_min_size(line.min, vec2(line.width() * (done / total).clamp(0.0, 1.0), 4.0)), 0.0, ACCENT);
            }
            let w = write(p, pos2(line.right() + 10.0, y), Align::Min, &format!("{word}{more}"), text(), MID);
            if button(ui, Rect::from_min_size(pos2(line.right() + 24.0 + w, y - 9.0), vec2(44.0, 18.0)), "Stop", true).clicked() {
                self.worker.stop();
            }
            return;
        }
        if let Some((tone, words)) = &self.message {
            let (icon, ink) = if *tone == Tone::Good { (Icon::Ok, ACCENT) } else { (Icon::Warn, WARN) };
            icons::draw(ui.painter(), pos2(r.left() + 15.0, y), 11.0, 1.8, icon, ink);
            let words = fitted(ui.painter(), words, text(), r.width() - 70.0);
            write(ui.painter(), pos2(r.left() + 26.0, y), Align::Min, &words, text(), INK);
            if icon_button(ui, Rect::from_min_size(pos2(r.right() - 26.0, y - 9.0), vec2(18.0, 18.0)), Icon::No, "Close the message").clicked() {
                self.message = None;
            }
            return;
        }
        let words = match (self.view, self.current().and_then(|d| Some((d.ready()?, d.shown.len(), d.path.display().to_string())))) {
            (View::Contents, Some((r, n, path))) => {
                let all = r.report.items.len();
                let some = if n == all { many(all, "item", "items") } else { format!("{} of {}", text::count(n as u64), many(all, "item", "items")) };
                format!("{some}   {path}")
            }
            _ => String::new(),
        };
        let words = fitted(ui.painter(), &words, text(), r.width() - 20.0);
        write(ui.painter(), pos2(r.left() + 9.0, y), Align::Min, &words, text(), LOW);
    }
}

/// Room of a fixed height with a text in the middle
pub fn empty(ui: &mut Ui, words: &str) {
    let (r, _) = strip(ui, ui.available_height().clamp(20.0, 60.0), Sense::hover());
    write(ui.painter(), r.center(), Align::Center, words, text(), LOW);
}
