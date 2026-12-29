//! Fenster, Reiter, Leisten und Tastatur.

use crate::dialogs::{Dialog, PdfAsk};
use crate::icons;
use crate::plan::{Event, Mode, Plan, Ready, Tool};
use crate::store::{Entry, State, Store, hash};
use crate::theme::*;
use eframe::egui::{self, Align, Align2, Color32, Context, CornerRadius, Frame, Key, Layout, Margin, Rect, Response, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use eframe::egui_wgpu::RenderState;
use lumen_arch_core::DEMO;
use lumen_arch_core::cadfile::{CadFile, FileKind, detect, write_safe};
use lumen_arch_core::geom::Box2;
use lumen_arch_core::measure::{MeasureKind, describe};
use lumen_arch_core::pdf::{self, PdfError, PdfInfo};
use lumen_arch_core::snap::Index;
use lumen_arch_gpu::{Painter, Picture, compile};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const LOGO: &[u8] = include_bytes!("../../../assets/logo.png");

pub enum Msg {
    Opened { tab: u64, plan: Box<Plan>, note: Option<String> },
    Space { tab: u64, space: String, ready: Box<Ready> },
    Pdf { tab: u64, ask: Box<PdfAsk>, preview: Option<Picture> },
    Password { tab: u64, name: String, data: pdf::Bytes, wrong: bool },
    Failed { tab: u64, text: String },
    Saved(Result<PathBuf, String>),
}

pub enum Body {
    /// Wird gerade gelesen; der Schalter bricht die Umwandlung ab.
    Busy(String, Arc<AtomicBool>),
    Plan(Box<Plan>),
}

pub struct Tab {
    pub id: u64,
    pub title: String,
    pub body: Body,
    /// Planblatt wird gebaut.
    pub busy: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Layers,
    Marks,
}

pub struct App {
    pub painter: Arc<Painter>,
    pub render: RenderState,
    pub store: Store,
    pub recent: Vec<Entry>,
    pub tabs: Vec<Tab>,
    /// None = Startseite
    pub active: Option<usize>,
    next: u64,
    pub mode: Mode,
    pub side: Option<Side>,
    filter: String,
    pub dialog: Option<Dialog>,
    toast: Option<(String, Instant)>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub ctx: Context,
    logo: egui::TextureHandle,
    /// Titel des Fensters.
    window: String,
    frames: Option<Vec<Instant>>,
}

pub fn texture(ctx: &Context, name: &str, p: &Picture) -> egui::TextureHandle {
    let img = egui::ColorImage::from_rgba_unmultiplied([p.w as usize, p.h as usize], &p.rgba);
    ctx.load_texture(name, img, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)))
}

fn explain(e: Box<dyn std::any::Any + Send>) -> String {
    let t = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
    format!("Die Datei ist beschädigt oder enthält etwas, das noch nicht unterstützt wird.\n\n{t}")
}

/// Baut ein Planblatt auf und lädt es auf die Grafikkarte.
fn prepare(file: &CadFile, space: &str, picture: Option<(Picture, Box2)>, painter: &Painter) -> Ready {
    let mut scene = file.scene(Some(space).filter(|s| !s.is_empty()));
    if let Some((_, b)) = &picture
        && !scene.paper
    {
        scene.image_box = Some(*b);
        scene.extents = scene.fit();
    }
    let index = Index::new(&scene);
    let gpu = painter.upload(&scene, compile(&scene), picture.as_ref().map(|p| &p.0));
    Ready { scene, index, gpu }
}

fn drop_ext(n: &str) -> &str {
    n.rsplit_once('.').filter(|(_, e)| ["dwg", "dxf", "pdf"].iter().any(|x| e.eq_ignore_ascii_case(x))).map_or(n, |x| x.0)
}

impl App {
    pub fn new(cc: &eframe::CreationContext, files: Vec<PathBuf>) -> App {
        setup(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| {
            o.input_options.max_click_dist = 8.0;
            o.input_options.max_click_duration = 3.0;
        });
        let render = cc.wgpu_render_state.clone().expect("Grafikschnittstelle");
        let painter = Arc::new(Painter::new(&render.adapter, &render.device, &render.queue));
        let store = Store::open();
        let (tx, rx) = channel();
        let logo = {
            let mut r = png::Decoder::new(std::io::Cursor::new(LOGO)).read_info().expect("Logo");
            let mut rgba = vec![0; r.output_buffer_size().unwrap_or(0)];
            let i = r.next_frame(&mut rgba).expect("Logo");
            texture(&cc.egui_ctx, "logo", &Picture { w: i.width, h: i.height, rgba })
        };
        let mut a = App {
            painter,
            render,
            recent: store.list(),
            store,
            tabs: Vec::new(),
            active: None,
            next: 1,
            mode: Mode { tool: Tool::Pan, snap: true, ortho: false },
            side: None,
            filter: String::new(),
            dialog: None,
            toast: None,
            tx,
            rx,
            ctx: cc.egui_ctx.clone(),
            logo,
            window: String::new(),
            frames: None,
        };
        for f in files {
            a.open(&f);
        }
        a
    }

    pub fn toast(&mut self, t: impl Into<String>) {
        self.toast = Some((t.into(), Instant::now()));
    }

    // ------------------------------------------------------------ Arbeit im Hintergrund

    /// Eigener Faden mit grossem Stapel (tief verschachtelte Blöcke); ein Absturz darin wird zur Fehlermeldung.
    fn work(&self, tab: u64, job: impl FnOnce() -> Result<Msg, String> + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let run = move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            let m = r.unwrap_or_else(|e| Err(explain(e))).unwrap_or_else(|text| Msg::Failed { tab, text });
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        if let Err(e) = std::thread::Builder::new().stack_size(64 << 20).spawn(run) {
            let _ = self.tx.send(Msg::Failed { tab, text: e.to_string() });
        }
    }

    fn new_tab(&mut self, title: String, text: String) -> u64 {
        let id = self.next;
        self.next += 1;
        self.tabs.push(Tab { id, title, body: Body::Busy(text, Arc::default()), busy: None });
        self.active = Some(self.tabs.len() - 1);
        id
    }

    fn select_open(&mut self, id: &str) -> bool {
        let i = self.tabs.iter().position(|t| matches!(&t.body, Body::Plan(p) if p.id == id));
        if i.is_some() {
            self.active = i;
        }
        i.is_some()
    }

    pub fn open(&mut self, path: &Path) {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
        let (id, _) = self.store.adopt(&path, "");
        if self.select_open(&id) {
            return;
        }
        let tab = self.new_tab(name.clone(), format!("Lese {name} …"));
        let (store, painter) = (self.store.clone(), self.painter.clone());
        self.work(tab, move || {
            let data = std::fs::read(&path).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => format!("„{}“ gibt es nicht mehr an diesem Ort.", path.display()),
                std::io::ErrorKind::PermissionDenied => format!("Kein Zugriff auf „{}“. Ist die Datei noch in einem anderen Programm offen?", path.display()),
                _ => format!("„{}“ lässt sich nicht lesen: {e}", path.display()),
            })?;
            match detect(&data) {
                FileKind::Pdf => Ok(inspect(tab, name, Arc::new(data), 1, String::new())),
                FileKind::Unknown => Err(format!("„{name}“ ist keine DWG-, DXF- oder PDF-Datei.")),
                k => {
                    let content = hash(&data);
                    let (id, changed) = store.adopt(&path, &content);
                    let state = store.load(&id);
                    let kind = if k == FileKind::Dwg { "DWG" } else { "DXF" };
                    let e = Entry { id, kind: kind.into(), title: name, when: 0, source: path, hash: content };
                    let note = (changed && !state.marks.is_empty()).then(|| "Der Plan wurde seit dem letzten Mal geändert. Bitte die Messungen prüfen.".to_string());
                    load(tab, data, e, state, None, &store, &painter, note)
                }
            }
        });
    }

    pub fn open_recent(&mut self, e: &Entry) {
        if self.select_open(&e.id) {
            return;
        }
        if !e.source.as_os_str().is_empty() {
            return self.open(&e.source.clone());
        }
        let tab = self.new_tab(e.title.clone(), format!("Öffne {} …", e.title));
        let (store, painter, e) = (self.store.clone(), self.painter.clone(), e.clone());
        self.work(tab, move || {
            let data = std::fs::read(store.cad(&e.id)).map_err(|_| "Der umgewandelte Plan fehlt im Programmordner. Bitte das PDF neu öffnen.".to_string())?;
            let (state, pic) = (store.load(&e.id), store.picture(&e.id));
            load(tab, data, e, state, pic, &store, &painter, None)
        });
    }

    pub fn open_demo(&mut self) {
        if self.select_open("beispielplan") {
            return;
        }
        let tab = self.new_tab("Beispielplan".into(), "Öffne Beispielplan …".into());
        let (store, painter) = (self.store.clone(), self.painter.clone());
        self.work(tab, move || {
            let e = Entry { id: "beispielplan".into(), kind: "DXF".into(), title: "Beispielplan".into(), when: 0, source: PathBuf::new(), hash: String::new() };
            write_safe(&store.cad(&e.id), DEMO).map_err(|e| e.to_string())?;
            let state = store.load(&e.id);
            load(tab, DEMO.to_vec(), e, state, None, &store, &painter, None)
        });
    }

    pub fn inspect_pdf(&mut self, tab: u64, name: String, data: pdf::Bytes, page: usize, password: String) {
        self.set_busy(tab, format!("Untersuche PDF, Seite {page} …"));
        self.work(tab, move || Ok(inspect(tab, name, data, page, password)));
    }

    pub fn convert_pdf(&mut self, a: PdfAsk) {
        let stop = self.set_busy(a.tab, "Wandle PDF in DXF um …".into());
        let (store, painter) = (self.store.clone(), self.painter.clone());
        self.work(a.tab, move || {
            let content = hash(&a.data);
            let scale = a.scale();
            let id = format!("{content}p{}s{}", a.info.page, scale.to_string().replace('.', "_"));
            let doc = pdf::convert(&a.data, a.info.page, scale, &a.password, &|| stop.load(Ordering::Relaxed)).map_err(|e| e.to_string())?;
            let dxf = CadFile::from_doc(doc).export_dxf()?;
            write_safe(&store.cad(&id), &dxf).map_err(|e| format!("Der umgewandelte Plan lässt sich nicht ablegen: {e}"))?;
            let mut state = store.load(&id);
            let picture = if a.under {
                let (w, h, rgba) = pdf::render(&a.data, a.info.page, &a.password, 6000).map_err(|e| e.to_string())?;
                state.light = true;
                Some((Picture { w, h, rgba }, Box2::new(0.0, 0.0, a.info.width_mm * scale, a.info.height_mm * scale)))
            } else {
                None
            };
            store.save_picture(&id, picture.as_ref().map(|(p, b)| (p, *b)))?;
            let title = drop_ext(&a.name).to_string() + &if a.info.pages > 1 { format!(" S. {}", a.info.page) } else { String::new() };
            let e = Entry { id, kind: format!("PDF als DXF, 1:{scale}"), title, when: 0, source: PathBuf::new(), hash: content };
            load(a.tab, dxf, e, state, picture, &store, &painter, None)
        });
    }

    fn set_busy(&mut self, tab: u64, text: String) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
            t.body = Body::Busy(text, stop.clone());
        }
        stop
    }

    fn switch_space(&mut self, space: String) {
        let (store, painter) = (self.store.clone(), self.painter.clone());
        let Some(t) = self.active.and_then(|i| self.tabs.get_mut(i)) else { return };
        let Body::Plan(p) = &mut t.body else { return };
        if p.space == space || t.busy.is_some() {
            return;
        }
        t.busy = Some(format!("Baue {} auf …", if space.is_empty() { "Modell" } else { &space }));
        let (tab, file, id) = (t.id, p.file.clone(), p.id.clone());
        self.work(tab, move || {
            let pic = if space.is_empty() { store.picture(&id) } else { None };
            let ready = Box::new(prepare(&file, &space, pic, &painter));
            Ok(Msg::Space { tab, space, ready })
        });
    }

    fn receive(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            let at = |tabs: &Vec<Tab>, id: u64| tabs.iter().position(|t| t.id == id);
            match m {
                Msg::Opened { tab, plan, note } => {
                    let Some(i) = at(&self.tabs, tab) else { continue };
                    if let Some(e) = self.store.find(&plan.id) {
                        self.tabs[i].title = e.title;
                    }
                    let empty = plan.scene.prims.is_empty() && plan.scene.image_box.is_none();
                    // Derselbe Plan war über einen anderen Weg schon offen: neu statt doppelt
                    if let Some(old) = self.tabs.iter().position(|t| matches!(&t.body, Body::Plan(p) if p.id == plan.id)) {
                        self.close(old);
                    }
                    let Some(i) = at(&self.tabs, tab) else { continue };
                    self.tabs[i].body = Body::Plan(plan);
                    self.recent = self.store.list();
                    if let Some(n) = note {
                        self.toast(n);
                    } else if empty {
                        self.toast("Der Plan enthält keine darstellbaren Objekte");
                    }
                }
                Msg::Space { tab, space, ready } => {
                    let Some(i) = at(&self.tabs, tab) else { continue };
                    self.tabs[i].busy = None;
                    if let Body::Plan(p) = &mut self.tabs[i].body {
                        p.show(space, *ready);
                    }
                }
                Msg::Pdf { tab, mut ask, preview } => {
                    if at(&self.tabs, tab).is_some() {
                        ask.preview = preview.map(|p| texture(&self.ctx, "vorschau", &p));
                        self.dialog = Some(Dialog::Pdf(ask));
                    }
                }
                Msg::Password { tab, name, data, wrong } => {
                    if at(&self.tabs, tab).is_some() {
                        self.dialog = Some(Dialog::Password { tab, name, data, wrong, text: String::new(), fresh: true });
                    }
                }
                Msg::Failed { tab, text } => {
                    let Some(i) = at(&self.tabs, tab) else { continue };
                    self.tabs[i].busy = None;
                    if matches!(self.tabs[i].body, Body::Busy(..)) {
                        self.close(i);
                    }
                    self.dialog = Some(Dialog::Error(text));
                }
                Msg::Saved(Ok(p)) => self.toast(format!("Gespeichert: {}", p.display())),
                Msg::Saved(Err(e)) => self.dialog = Some(Dialog::Error(e)),
            }
        }
    }

    // ------------------------------------------------------------ Aktionen

    pub fn plan(&mut self) -> Option<&mut Plan> {
        match &mut self.tabs.get_mut(self.active?)?.body {
            Body::Plan(p) => Some(p),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        self.active.and_then(|i| self.tabs.get(i)).map(|t| t.title.clone()).unwrap_or_default()
    }

    pub fn keep(&mut self) {
        let store = self.store.clone();
        if let Some(p) = self.plan() {
            let id = p.id.clone();
            if let Err(e) = store.save(&id, p.collect()) {
                self.toast(format!("Die Messungen lassen sich nicht speichern: {e}"));
            }
        }
    }

    pub fn close(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        let mut t = self.tabs.remove(i);
        match &mut t.body {
            Body::Plan(p) => {
                let _ = self.store.save(&p.id.clone(), p.collect());
                p.release(&self.render);
            }
            Body::Busy(_, stop) => stop.store(true, Ordering::Relaxed),
        }
        self.active = match self.active {
            Some(a) if a > i => Some(a - 1),
            Some(a) if a == i => (!self.tabs.is_empty()).then(|| i.min(self.tabs.len() - 1)),
            a => a,
        };
    }

    pub fn close_tab(&mut self, id: u64) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            self.close(i);
        }
    }

    pub fn use_tool(&mut self, t: Tool) {
        self.mode.tool = t;
        if let Some(p) = self.plan() {
            p.cancel();
        }
    }

    fn pick_files(&mut self, frame: &eframe::Frame) {
        #[cfg(windows)]
        {
            let l = rfd::FileDialog::new()
                .set_title("Plan öffnen")
                .set_parent(frame)
                .add_filter("Pläne (DWG, DXF, PDF)", &["dwg", "dxf", "pdf"])
                .add_filter("Alle Dateien", &["*"])
                .pick_files();
            for p in l.unwrap_or_default() {
                self.open(&p);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = frame;
            self.toast("Die Dateiauswahl gibt es nur unter Windows");
        }
    }

    pub fn save_dxf(&mut self, frame: &eframe::Frame) {
        let name = drop_ext(&self.title()).to_string() + ".dxf";
        let Some(p) = self.plan() else { return };
        let (file, dxf) = (p.file.clone(), p.dxf.clone());
        #[cfg(windows)]
        let to = rfd::FileDialog::new().set_title("Als DXF speichern").set_parent(frame).add_filter("DXF-Zeichnung", &["dxf"]).set_file_name(&name).save_file();
        #[cfg(not(windows))]
        let to = {
            let _ = frame;
            std::env::var_os("LUMEN_ARCH_SPEICHERN").map(|d| PathBuf::from(d).join(&name))
        };
        let Some(to) = to else { return };
        self.toast("Schreibe DXF …");
        self.work(0, move || {
            let r = match dxf {
                Some(d) => write_safe(&to, &d).map_err(|e| e.to_string()), // DXF bleibt unverändert
                None => file.export_dxf().and_then(|d| write_safe(&to, &d).map_err(|e| e.to_string())),
            };
            Ok(Msg::Saved(r.map(|_| to).map_err(|e| format!("Die DXF-Datei lässt sich nicht schreiben: {e}"))))
        });
    }

    pub fn copy_marks(&mut self) {
        let title = self.title();
        let Some(p) = self.plan() else { return };
        if p.marks.is_empty() {
            return self.toast("Noch keine Messungen zum Kopieren");
        }
        let mut t = format!("{title}\n{}\n\n", p.scene.name);
        for (i, m) in p.marks.iter().enumerate() {
            t += &format!("{}. {}: {}  ({})\n", i + 1, m.title(), m.main(&p.ruler), m.detail(&p.ruler));
        }
        let n = p.marks.len();
        self.ctx.copy_text(t);
        self.toast(if n == 1 { "Messung kopiert".into() } else { format!("{n} Messungen kopiert") });
    }

    fn escape(&mut self) {
        let done = self.plan().is_some_and(|p| p.cancel());
        if !done && self.mode.tool != Tool::Pan {
            self.mode.tool = Tool::Pan;
        }
    }

    fn undo(&mut self) {
        if self.plan().is_some_and(|p| p.undo()) {
            self.keep();
        }
    }

    fn finish(&mut self) {
        let tool = self.mode.tool;
        let e = self.plan().and_then(|p| p.finish(tool));
        self.handle(e);
    }

    fn handle(&mut self, e: Option<Event>) {
        match e {
            Some(Event::Changed) => self.keep(),
            Some(Event::Calibrate(raw)) => {
                self.mode.tool = Tool::Pan;
                self.dialog = Some(Dialog::Calibrate { raw, text: String::new(), bad: false, fresh: true });
            }
            None => {}
        }
    }

    fn toggle_side(&mut self, s: Side) {
        self.side = if self.side == Some(s) { None } else { Some(s) };
    }

    fn keys(&mut self, frame: &eframe::Frame) {
        let ctx = self.ctx.clone();
        if self.dialog.is_some() || ctx.text_edit_focused() {
            return;
        }
        // Im Plan gehören die Tasten den Werkzeugen, nicht einem zufällig markierten Knopf
        if self.active.is_some()
            && let Some(id) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        let keys: Vec<(Key, bool, bool)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers: m, .. } if !m.alt => Some((*key, m.ctrl, m.shift)),
                    _ => None,
                })
                .collect()
        });
        // Strg+C kommt als eigenes Ereignis an
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            self.copy_marks();
        }
        for (k, ctrl, shift) in keys {
            let n = self.tabs.len();
            match (k, ctrl) {
                (Key::O, true) => self.pick_files(frame),
                (Key::S, true) => self.save_dxf(frame),
                (Key::W | Key::F4, true) => {
                    if let Some(i) = self.active {
                        self.close(i);
                    }
                }
                (Key::Tab, true) if n > 0 => {
                    // Startseite gehört zur Reihe dazu
                    let at = self.active.map_or(0, |i| i + 1);
                    let to = if shift { (at + n) % (n + 1) } else { (at + 1) % (n + 1) };
                    self.active = to.checked_sub(1);
                }
                (Key::Z, true) | (Key::Backspace, false) => self.undo(),
                (Key::F1, _) => self.dialog = Some(Dialog::Keys),
                (Key::F12, _) => self.frames = if self.frames.is_some() { None } else { Some(Vec::new()) },
                (_, true) => {}
                (Key::Escape, _) => self.escape(),
                (Key::Enter, _) => self.finish(),
                (Key::V | Key::Num1, _) => self.use_tool(Tool::Pan),
                (Key::D | Key::Num2, _) => self.use_tool(Tool::Distance),
                (Key::K | Key::Num3, _) => self.use_tool(Tool::Chain),
                (Key::F | Key::Num4, _) => self.use_tool(Tool::Area),
                (Key::W | Key::Num5, _) => self.use_tool(Tool::Angle),
                (Key::O | Key::Num6, _) => self.use_tool(Tool::Info),
                (Key::P | Key::F3, _) => self.toggle_snap(),
                (Key::R | Key::F8, _) => self.toggle_ortho(),
                (Key::E, _) => self.toggle_side(Side::Layers),
                (Key::M, _) => self.toggle_side(Side::Marks),
                (Key::H, _) => self.toggle_light(),
                (Key::Home, _) => {
                    if let Some(p) = self.plan() {
                        p.fit();
                    }
                }
                _ => {}
            }
        }
    }

    fn toggle_snap(&mut self) {
        self.mode.snap ^= true;
        self.toast(if self.mode.snap { "Fang ein: Ecken, Mitten, Zentren, Schnittpunkte" } else { "Fang aus" });
    }
    fn toggle_ortho(&mut self) {
        self.mode.ortho ^= true;
        self.toast(if self.mode.ortho { "Nur waagrecht oder senkrecht messen" } else { "In jede Richtung messen" });
    }
    fn toggle_light(&mut self) {
        if let Some(p) = self.plan() {
            p.state.light ^= true;
            self.keep();
        }
    }

    // ------------------------------------------------------------ Oberfläche

    fn tab_bar(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let mut close = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let r = ui.allocate_response(vec2(38.0, 36.0), Sense::click()).on_hover_text("Startseite");
            if self.active.is_none() || r.hovered() {
                ui.painter().rect_filled(r.rect, 12.0, if self.active.is_none() { CARD_HI } else { CARD });
            }
            ui.painter().image(self.logo.id(), Rect::from_center_size(r.rect.center(), Vec2::splat(24.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            if r.clicked() {
                self.active = None;
            }
            let room = (ui.available_width() - 150.0).max(80.0);
            let w = (room / self.tabs.len().max(1) as f32 - 6.0).clamp(64.0, 220.0);
            egui::ScrollArea::horizontal().max_width(room).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                for (i, t) in self.tabs.iter().enumerate() {
                    let on = self.active == Some(i);
                    let r = ui.allocate_response(vec2(w, 36.0), Sense::click());
                    let g = ui.painter();
                    let bg = if on { CARD_HI } else if r.hovered() { CARD } else { Color32::TRANSPARENT };
                    g.rect_filled(r.rect, 12.0, bg);
                    let x = Rect::from_center_size(pos2(r.rect.right() - 18.0, r.rect.center().y), Vec2::splat(22.0));
                    let xr = ui.interact(x, r.id.with("x"), Sense::click()).on_hover_text("Schliessen (Strg+W)");
                    let g = ui.painter();
                    if xr.hovered() {
                        g.rect_filled(x, 8.0, CARD_TOP);
                    }
                    if on || r.hovered() || xr.hovered() {
                        icons::draw(g, x.shrink(4.0), icons::CLOSE, DIM);
                    }
                    let mut job = egui::text::LayoutJob::simple_singleline(t.title.clone(), if on { medium(14.0) } else { regular(14.0) }, if on { TEXT } else { DIM });
                    job.wrap = egui::text::TextWrapping::truncate_at_width(w - 46.0);
                    let gal = g.layout_job(job);
                    g.galley(pos2(r.rect.left() + 14.0, r.rect.center().y - gal.size().y / 2.0), gal, TEXT);
                    let r = r.on_hover_text(&t.title);
                    if xr.clicked() || r.middle_clicked() {
                        close = Some(i);
                    } else if r.clicked() {
                        self.active = Some(i);
                    }
                }
            });
            if icon_button(ui, icons::OPEN, "Plan öffnen (Strg+O)", false).clicked() {
                self.pick_files(frame);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let has = self.plan().is_some();
                let more = icon_button(ui, icons::MORE, "Menü", false);
                egui::Popup::menu(&more).show(|ui| self.menu(ui, frame, has));
                if has {
                    if icon_button(ui, icons::LIST, "Messungen (M)", self.side == Some(Side::Marks)).clicked() {
                        self.toggle_side(Side::Marks);
                    }
                    if icon_button(ui, icons::LAYERS, "Ebenen (E)", self.side == Some(Side::Layers)).clicked() {
                        self.toggle_side(Side::Layers);
                    }
                }
            });
        });
        if let Some(i) = close {
            self.close(i);
        }
    }

    fn menu(&mut self, ui: &mut Ui, frame: &eframe::Frame, has: bool) {
        ui.set_min_width(250.0);
        let item = |ui: &mut Ui, t: &str, k: &str, on: bool| {
            let r = ui.add_enabled(on, egui::Button::new(t).shortcut_text(k).fill(Color32::TRANSPARENT).min_size(vec2(250.0, 32.0)));
            if r.clicked() {
                ui.close();
            }
            r.clicked()
        };
        if item(ui, "Plan öffnen …", "Strg+O", true) {
            self.pick_files(frame);
        }
        if item(ui, "Als DXF speichern …", "Strg+S", has) {
            self.save_dxf(frame);
        }
        if item(ui, "Messungen kopieren", "Strg+C", has) {
            self.copy_marks();
        }
        ui.separator();
        if item(ui, "Einheit und Massstab …", "", has) {
            self.dialog = Some(Dialog::Unit);
        }
        if let Some(p) = self.plan() {
            let (light, weights) = (p.state.light, p.state.weights);
            if item(ui, if light { "Dunkler Hintergrund" } else { "Heller Hintergrund" }, "H", true) {
                self.toggle_light();
            }
            if item(ui, if weights { "Linienstärken ausblenden" } else { "Linienstärken zeigen" }, "", true) {
                if let Some(p) = self.plan() {
                    p.state.weights ^= true;
                }
                self.keep();
            }
        }
        ui.separator();
        if item(ui, "Über diese Datei …", "", has) {
            self.dialog = Some(Dialog::Info { speed: None });
        }
        if item(ui, "Tastenkürzel …", "F1", true) {
            self.dialog = Some(Dialog::Keys);
        }
        if item(ui, "Über Lumen Arch …", "", true) {
            self.dialog = Some(Dialog::About);
        }
    }

    fn home(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let w = 640f32.min(ui.available_width() - 48.0);
            let side = (ui.available_width() - w) / 2.0;
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(w);
                    ui.add_space(44.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::Image::new((self.logo.id(), Vec2::splat(68.0))));
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            ui.label(RichText::new("Lumen Arch").font(wide(30.0)).color(TEXT));
                            ui.label(RichText::new("Pläne öffnen und messen").size(16.0).color(FAINT));
                        });
                    });
                    ui.add_space(26.0);
                    if main_button(ui, "Plan öffnen", w).clicked() {
                        self.pick_files(frame);
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("DWG, DXF oder PDF, auch mehrere auf einmal. Oder einfach hierher ziehen. Ein PDF wird in DXF umgewandelt und gleich geöffnet.").color(FAINT));
                    ui.add_space(26.0);
                    if !self.recent.is_empty() {
                        ui.label(RichText::new("Zuletzt geöffnet").font(medium(14.0)).color(DIM));
                        ui.add_space(4.0);
                        for e in self.recent.clone() {
                            self.recent_row(ui, &e);
                        }
                        ui.add_space(14.0);
                    }
                    if !self.recent.iter().any(|e| e.id == "beispielplan") {
                        let r = row(ui, "Beispielplan", "Kleine Wohnung zum Ausprobieren", |g, r| icons::draw(g, r.shrink(9.0), icons::SHEET, DIM));
                        if r.clicked() {
                            self.open_demo();
                        }
                    }
                    ui.add_space(40.0);
                });
            });
        });
    }

    fn recent_row(&mut self, ui: &mut Ui, e: &Entry) {
        let place = e.source.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let sub = [e.kind.as_str(), &day(e.when), &place].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
        let tag = if e.kind.starts_with("PDF") { "PDF" } else { &e.kind };
        let r = row(ui, &e.title, &sub, |g, r| {
            g.rect_filled(r, 12.0, ACTIVE);
            g.text(r.center(), Align2::CENTER_CENTER, tag, medium(12.0), ON_ACTIVE);
        });
        let x = Rect::from_center_size(pos2(r.rect.right() - 26.0, r.rect.center().y), Vec2::splat(32.0));
        let xr = ui.interact(x, r.id.with("weg"), Sense::click()).on_hover_text("Aus der Liste entfernen");
        if r.hovered() || xr.hovered() {
            ui.painter().rect_filled(x, 10.0, if xr.hovered() { CARD_TOP } else { CARD_HI });
            icons::draw(ui.painter(), x.shrink(6.0), icons::TRASH, DIM);
        }
        if xr.clicked() {
            self.dialog = Some(Dialog::Remove(e.clone()));
        } else if r.clicked() {
            self.open_recent(e);
        }
    }

    fn side_panel(&mut self, ui: &mut Ui, side: Side) {
        match side {
            Side::Layers => self.layer_panel(ui),
            Side::Marks => self.mark_panel(ui),
        }
    }

    fn layer_panel(&mut self, ui: &mut Ui) {
        let mut filter = std::mem::take(&mut self.filter);
        ui.label(RichText::new("Ebenen").font(wide(18.0)).color(TEXT));
        ui.add_space(4.0);
        ui.add(egui::TextEdit::singleline(&mut filter).hint_text("Ebene suchen").desired_width(f32::INFINITY).margin(vec2(10.0, 7.0)));
        ui.add_space(4.0);
        if let Some(p) = self.plan() {
            let find = filter.to_lowercase();
            let mut l: Vec<usize> =
                (0..p.scene.layers.len()).filter(|i| p.scene.layers[*i].count > 0 && p.scene.layers[*i].name.to_lowercase().contains(&find)).collect();
            l.sort_by_key(|i| p.scene.layers[*i].name.to_lowercase());
            let mut changed = false;
            ui.horizontal(|ui| {
                let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                for (t, on) in [("Alle ein", true), ("Alle aus", false)] {
                    if pill(ui, t, vec2(w, 32.0), false).clicked() {
                        l.iter().for_each(|i| p.scene.layers[*i].visible = on);
                        changed = true;
                    }
                }
            });
            ui.add_space(2.0);
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 34.0, l.len(), |ui, rows| {
                for i in &l[rows] {
                    let layer = &mut p.scene.layers[*i];
                    let r = ui.allocate_response(vec2(ui.available_width(), 34.0), Sense::click()).on_hover_text(format!("{}\nDoppelklick: nur diese Ebene", layer.name));
                    let g = ui.painter();
                    if r.hovered() {
                        g.rect_filled(r.rect, 10.0, CARD_HI);
                    }
                    let y = r.rect.center().y;
                    let (icon, c) = if layer.visible { (icons::EYE, ACCENT) } else { (icons::EYE_OFF, FAINT) };
                    icons::draw(g, Rect::from_center_size(pos2(r.rect.left() + 18.0, y), Vec2::splat(18.0)), icon, c);
                    g.circle_filled(pos2(r.rect.left() + 42.0, y), 6.0, swatch(layer.color));
                    let n = g.text(pos2(r.rect.right() - 8.0, y), Align2::RIGHT_CENTER, lumen_arch_core::measure::number(layer.count as f64, 0, 0), regular(12.0), FAINT);
                    let mut job = egui::text::LayoutJob::simple_singleline(layer.name.clone(), regular(14.0), if layer.visible { TEXT } else { FAINT });
                    job.wrap = egui::text::TextWrapping::truncate_at_width(n.left() - r.rect.left() - 64.0);
                    let gal = g.layout_job(job);
                    g.galley(pos2(r.rect.left() + 56.0, y - gal.size().y / 2.0), gal, TEXT);
                    if r.double_clicked() {
                        let i = *i;
                        p.scene.layers.iter_mut().enumerate().for_each(|(k, l)| l.visible = k == i);
                        changed = true;
                    } else if r.clicked() {
                        layer.visible ^= true;
                        changed = true;
                    }
                }
            });
            if changed {
                p.layers_changed();
            }
        }
        self.filter = filter;
    }

    fn mark_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Messungen").font(wide(18.0)).color(TEXT));
        let Some(p) = self.plan() else { return };
        if p.marks.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new("Noch keine. Wähle links Distanz, Kette, Fläche oder Winkel.").color(FAINT));
            return;
        }
        ui.label(RichText::new("Bleiben beim Plan gespeichert").color(FAINT));
        ui.add_space(4.0);
        let mut remove = None;
        let height = ui.available_height() - 48.0;
        egui::ScrollArea::vertical().auto_shrink(false).max_height(height).show(ui, |ui| {
            for (i, m) in p.marks.iter().enumerate() {
                let r = Frame::new().fill(CARD_HI).corner_radius(14).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let icon = match m.kind {
                            MeasureKind::Area => icons::AREA,
                            MeasureKind::Angle => icons::ANGLE,
                            MeasureKind::Chain => icons::CHAIN,
                            MeasureKind::Distance => icons::DISTANCE,
                        };
                        let (s, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                        icons::draw(ui.painter(), s, icon, ACCENT);
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width() - 36.0 - ui.spacing().item_spacing.x);
                            ui.label(RichText::new(m.main(&p.ruler)).font(medium(16.0)).color(TEXT));
                            ui.add(egui::Label::new(RichText::new(format!("{}  ·  {}", m.title(), m.detail(&p.ruler).replace('Δ', ""))).size(12.5).color(FAINT)).wrap());
                        });
                        if icon_button(ui, icons::TRASH, "Messung löschen", false).clicked() {
                            remove = Some(i);
                        }
                    });
                });
                ui.add_space(2.0);
                let _ = r;
            }
        });
        if let Some(i) = remove {
            p.marks.remove(i);
        }
        let n = p.marks.len();
        ui.horizontal(|ui| {
            let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
            if pill(ui, "Alle löschen", vec2(w, 36.0), false).clicked() {
                self.dialog = Some(Dialog::ClearMarks(n));
            }
            if pill(ui, "Kopieren", vec2(w, 36.0), true).clicked() {
                self.copy_marks();
            }
        });
        if remove.is_some() {
            self.keep();
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let mut to = None;
        let mut unit = false;
        if let Some(p) = self.plan() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = ui.add(egui::Button::new(RichText::new(p.unit_text()).font(regular(13.0)).color(if p.unit_doubtful() { WARN } else { DIM })).fill(Color32::TRANSPARENT));
                    unit = r.on_hover_text("Einheit und Massstab").clicked();
                    if let Some(q) = p.pointer.map(|q| p.hit.map_or(q, |h| h.p)) {
                        let f = |v: f64| lumen_arch_core::measure::number(v, 0, 3);
                        ui.label(RichText::new(format!("x {}   y {}", f(q.x), f(q.y))).size(13.0).color(FAINT));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                            for n in std::iter::once("").chain(p.file.layouts.iter().map(String::as_str)) {
                                let on = p.space == n;
                                let t = RichText::new(if n.is_empty() { "Modell" } else { n }).font(if on { medium(13.0) } else { regular(13.0) }).color(if on { ON_ACTIVE } else { DIM });
                                let b = egui::Button::new(t).fill(if on { ACTIVE } else { Color32::TRANSPARENT }).corner_radius(10);
                                if ui.add(b).clicked() {
                                    to = Some(n.to_string());
                                }
                            }
                        });
                    });
                });
            });
        }
        if let Some(n) = to {
            self.keep();
            self.switch_space(n);
        }
        if unit {
            self.dialog = Some(Dialog::Unit);
        }
    }

    fn tool_bar(&mut self, ctx: &Context, area: Rect) {
        egui::Area::new(egui::Id::unique("werkzeuge")).fixed_pos(area.min + vec2(14.0, 14.0)).constrain(false).show(ctx, |ui| {
            Frame::new().fill(CARD).corner_radius(22).inner_margin(6).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                for (t, icon, name, tip) in [
                    (Tool::Pan, icons::PAN, "Ansicht", "Verschieben und zoomen (V)"),
                    (Tool::Distance, icons::DISTANCE, "Distanz", "Strecke zwischen zwei Punkten (D)"),
                    (Tool::Chain, icons::CHAIN, "Kette", "Mehrere Strecken zusammenzählen (K)"),
                    (Tool::Area, icons::AREA, "Fläche", "Fläche und Umfang (F)"),
                    (Tool::Angle, icons::ANGLE, "Winkel", "Winkel aus drei Punkten (W)"),
                    (Tool::Info, icons::INFO, "Objekt", "Objekt anklicken: Länge, Radius, Fläche, Ebene (O)"),
                ] {
                    let on = self.mode.tool == t;
                    if tool_button(ui, icon, name, on).on_hover_text(tip).clicked() {
                        self.use_tool(t);
                    }
                }
                ui.add_space(4.0);
                let (l, _) = ui.allocate_exact_size(vec2(68.0, 1.0), Sense::hover());
                ui.painter().rect_filled(l.shrink2(vec2(12.0, 0.0)), 0.0, CARD_TOP);
                ui.add_space(4.0);
                if tool_button(ui, icons::SNAP, "Fang", self.mode.snap).on_hover_text("Punkte fangen (P oder F3)").clicked() {
                    self.toggle_snap();
                }
                if tool_button(ui, icons::ORTHO, "Gerade", self.mode.ortho).on_hover_text("Nur waagrecht oder senkrecht (R oder F8, vorübergehend: Umschalt halten)").clicked() {
                    self.toggle_ortho();
                }
                if tool_button(ui, icons::FIT, "Alles", false).on_hover_text("Ganzen Plan zeigen (Pos1 oder Doppelklick mit der mittleren Taste)").clicked()
                    && let Some(p) = self.plan()
                {
                    p.fit();
                }
            });
        });
    }

    /// Karte mit dem laufenden Mass.
    fn card(&mut self, ctx: &Context, area: Rect) {
        let tool = self.mode.tool;
        if tool == Tool::Pan {
            return;
        }
        let Some(p) = self.plan() else { return };
        let mut big: String;
        let mut detail: String;
        let mut finish = false;
        let mut undo = false;
        if tool == Tool::Info {
            match p.picked {
                Some(i) => {
                    let q = &p.scene.prims[i];
                    big = q.name.to_string();
                    detail = describe(&p.scene, q, &p.ruler).into_iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join("   ");
                }
                None if p.missed => {
                    big = "Nichts getroffen".into();
                    detail = "Klicke direkt auf eine Linie, einen Text oder eine Fläche".into();
                }
                None => {
                    big = "Objekt anklicken".into();
                    detail = "Zeigt Länge, Radius, Fläche und Ebene".into();
                }
            }
        } else {
            let n = p.current.as_ref().map_or(0, |c| c.pts.len());
            finish = matches!(tool, Tool::Chain | Tool::Area) && p.current.as_ref().is_some_and(|c| c.valid());
            undo = n > 0 || (!p.marks.is_empty() && tool != Tool::Calibrate);
            let kind = match tool {
                Tool::Chain => MeasureKind::Chain,
                Tool::Area => MeasureKind::Area,
                Tool::Angle => MeasureKind::Angle,
                _ => MeasureKind::Distance,
            };
            let live = p.preview(tool).filter(|m| m.valid());
            let last = p.marks.last().filter(|m| n == 0 && tool != Tool::Calibrate && m.kind == kind);
            if let Some(m) = live.as_ref().or(last) {
                big = m.main(&p.ruler);
                detail = m.detail(&p.ruler);
            } else {
                big = match (tool, n) {
                    (Tool::Angle, 0) => "Erster Schenkel",
                    (_, 0) => "Startpunkt",
                    (Tool::Angle, 1) => "Scheitelpunkt",
                    (Tool::Distance | Tool::Calibrate, _) => "Endpunkt",
                    _ => "Nächster Punkt",
                }
                .into();
                detail = if tool == Tool::Calibrate { "Strecke anklicken, deren echte Länge du kennst" } else { "Mit der linken Taste setzen, Esc bricht ab" }.into();
            }
            if finish {
                detail += "   ·   Rechtsklick oder Enter: fertig";
            }
        }
        if detail.len() > 400 {
            detail = detail.chars().take(400).collect::<String>() + " …";
        }
        if big.is_empty() {
            big = "Objekt".into();
        }
        let (mut do_undo, mut do_finish) = (false, false);
        egui::Area::new(egui::Id::unique("mass")).pivot(Align2::CENTER_BOTTOM).fixed_pos(pos2(area.center().x, area.max.y - 14.0)).show(ctx, |ui| {
            Frame::new().fill(CARD).corner_radius(20).inner_margin(Margin::symmetric(20, 11)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_min_width(300.0);
                        ui.set_max_width((area.width() - 360.0).clamp(300.0, 620.0));
                        ui.label(RichText::new(big).font(wide(24.0)).color(TEXT));
                        ui.label(RichText::new(detail.replace('Δ', "")).size(13.5).color(DIM));
                    });
                    if undo {
                        do_undo = icon_button(ui, icons::UNDO, "Letzten Punkt zurück (Rücktaste)", false).clicked();
                    }
                    if finish {
                        do_finish = pill(ui, "Fertig", vec2(92.0, 38.0), true).clicked();
                    }
                });
            });
        });
        if do_undo {
            self.undo();
        }
        if do_finish {
            self.finish();
        }
    }

    fn plan_view(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let ctx = ui.ctx().clone();
        let Some(i) = self.active else { return };
        let mut stop = false;
        let mut event = None;
        let mut ready = false;
        match &mut self.tabs[i].body {
            Body::Busy(text, _) => {
                if self.dialog.is_none() {
                    stop = waiting(ui, area, text, true);
                }
            }
            Body::Plan(p) => {
                event = p.canvas(ui, &self.mode, &self.painter, &self.render);
                ready = true;
            }
        }
        if let Some(t) = self.tabs[i].busy.clone() {
            ui.painter().rect_filled(area, 0.0, BG.gamma_multiply(0.75));
            waiting(ui, area, &t, false);
        }
        if stop {
            return self.close(i);
        }
        self.handle(event);
        if ready {
            self.tool_bar(&ctx, area);
            self.card(&ctx, area);
        }
    }

    fn drop_files(&mut self, ctx: &Context) {
        let (files, hover) = ctx.input(|i| (i.raw.dropped_files.clone(), !i.raw.hovered_files.is_empty()));
        for f in files {
            self.open(f.path());
        }
        if hover {
            let g = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("ablegen")));
            let r = ctx.content_rect().shrink(18.0);
            g.rect(r, 24.0, BG.gamma_multiply(0.88), Stroke::new(3.0, ACCENT), egui::StrokeKind::Inside);
            g.text(r.center(), Align2::CENTER_CENTER, "Loslassen zum Öffnen", wide(28.0), TEXT);
        }
    }

    fn show_toast(&mut self, ctx: &Context) {
        let Some((t, since)) = &self.toast else { return };
        let long = Duration::from_millis(2600 + 25 * t.len() as u64);
        if since.elapsed() > long {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::unique("hinweis")).order(egui::Order::Foreground).anchor(Align2::CENTER_TOP, vec2(0.0, 64.0)).interactable(false).show(ctx, |ui| {
            Frame::new().fill(CARD_TOP).corner_radius(18).inner_margin(Margin::symmetric(18, 10)).show(ui, |ui| {
                ui.set_max_width(620.0);
                ui.label(RichText::new(t).color(TEXT));
            });
        });
        ctx.request_repaint_after(long.saturating_sub(since.elapsed()) + Duration::from_millis(20));
    }

    /// F12: Bilder pro Sekunde während der Bewegung.
    fn show_frames(&mut self, ctx: &Context) {
        let Some(f) = &mut self.frames else { return };
        let now = Instant::now();
        f.retain(|t| now - *t < Duration::from_secs(1));
        f.push(now);
        let n = f.len();
        let gpu = self.plan().map_or(0, |p| p.gpu_time.load(Ordering::Relaxed));
        let g = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("tempo")));
        let i = self.render.adapter.get_info();
        let text = format!("{n} Bilder/s   Plan {:.1} ms   {} ({:?})", gpu as f32 / 1000.0, i.name, i.backend);
        g.text(ctx.content_rect().right_top() + vec2(-14.0, 58.0), Align2::RIGHT_TOP, text, regular(12.5), WARN);
    }
}

#[allow(clippy::too_many_arguments)]
fn load(tab: u64, data: Vec<u8>, e: Entry, state: State, picture: Option<(Picture, Box2)>, store: &Store, painter: &Painter, note: Option<String>) -> Result<Msg, String> {
    let dxf = (detect(&data) == FileKind::Dxf).then(|| Arc::new(data.clone()));
    let file = CadFile::read(data).map_err(|e| format!("Die Zeichnung lässt sich nicht lesen.\n\n{e}"))?;
    let mut space = String::new();
    let mut ready = prepare(&file, "", picture, painter);
    if ready.scene.prims.is_empty()
        && ready.scene.image_box.is_none()
        && let Some(l) = file.layouts.first()
    {
        space.clone_from(l);
        ready = prepare(&file, l, None, painter);
    }
    if file.warnings > 0 && ready.scene.prims.is_empty() && ready.scene.image_box.is_none() {
        return Err("Die Datei ist beschädigt oder unvollständig, es liess sich nichts daraus lesen. Vielleicht wurde sie nicht fertig kopiert oder heruntergeladen.".into());
    }
    store.touch(e.clone());
    let plan = Box::new(Plan::new(e.id, e.kind, Arc::new(file), dxf, state, space, ready));
    Ok(Msg::Opened { tab, plan, note })
}

fn inspect(tab: u64, name: String, data: pdf::Bytes, page: usize, password: String) -> Msg {
    match pdf::inspect(&data, page, &password) {
        Ok(info) => {
            let info: PdfInfo = info;
            let preview = std::panic::catch_unwind(|| pdf::render(&data, info.page, &password, 1100)).ok().and_then(Result::ok);
            let preview = preview.map(|(w, h, rgba)| Picture { w, h, rgba });
            Msg::Pdf { tab, ask: Box::new(PdfAsk::new(tab, name, data, info, password)), preview }
        }
        Err(PdfError::Password) => Msg::Password { tab, name, data, wrong: !password.is_empty() },
        Err(e) => Msg::Failed { tab, text: e.to_string() },
    }
}

fn swatch(c: u32) -> Color32 {
    match c {
        lumen_arch_core::scene::FG | lumen_arch_core::scene::BG => TEXT,
        c => {
            let v = |s: u32| ((c >> s & 255) as f32).max(40.0) as u8;
            Color32::from_rgb(v(16), v(8), v(0))
        }
    }
}

fn day(when: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let ago = now.saturating_sub(when);
    match ago {
        0..60 => "gerade eben".into(),
        60..3600 => format!("vor {} min", ago / 60),
        3600..86_400 => format!("vor {} h", ago / 3600),
        86_400..172_800 => "gestern".into(),
        _ => {
            // Tage seit 1970 → Datum (Verfahren von Howard Hinnant)
            let z = (when / 86_400) as i64 + 719_468;
            let (era, doe) = (z / 146_097, z % 146_097);
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let m = if mp < 10 { mp + 3 } else { mp - 9 };
            format!("{}.{}.{}", doy - (153 * mp + 2) / 5 + 1, m, yoe + era * 400 + (m <= 2) as i64)
        }
    }
}

fn waiting(ui: &mut Ui, area: Rect, text: &str, stop: bool) -> bool {
    let mut clicked = false;
    let r = Rect::from_center_size(area.center(), vec2(520.0, 170.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Center)), |ui| {
        ui.add(egui::Spinner::new().size(44.0).color(ACCENT));
        ui.add_space(12.0);
        ui.label(RichText::new(text).size(16.0).color(DIM));
        ui.add_space(12.0);
        if stop {
            clicked = ui.button("Abbrechen").clicked();
        }
    });
    clicked
}

pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str, on: bool) -> Response {
    let r = ui.allocate_response(Vec2::splat(36.0), Sense::click());
    let bg = if on { ACTIVE } else if r.hovered() { CARD_TOP } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(r.rect, 12.0, bg);
    icons::draw(ui.painter(), r.rect.shrink(8.0), icon, if on { ON_ACTIVE } else { DIM });
    r.on_hover_text(tip)
}

fn tool_button(ui: &mut Ui, icon: &str, name: &str, on: bool) -> Response {
    let r = ui.allocate_response(vec2(68.0, 52.0), Sense::click());
    let bg = if on { ACTIVE } else if r.hovered() { CARD_HI } else { Color32::TRANSPARENT };
    let c = if on { ON_ACTIVE } else { DIM };
    ui.painter().rect_filled(r.rect, CornerRadius::same(16), bg);
    icons::draw(ui.painter(), Rect::from_center_size(r.rect.center() - vec2(0.0, 9.0), Vec2::splat(21.0)), icon, c);
    ui.painter().text(r.rect.center() + vec2(0.0, 13.0), Align2::CENTER_CENTER, name, regular(12.0), c);
    r
}

pub fn main_button(ui: &mut Ui, text: &str, w: f32) -> Response {
    pill(ui, text, vec2(w, 48.0), true)
}

/// Runder Knopf mit Text in der Mitte.
pub fn pill(ui: &mut Ui, text: &str, size: Vec2, main: bool) -> Response {
    let r = ui.add_sized(size, egui::Button::new("").fill(Color32::TRANSPARENT).frame(false));
    let (bg, c) = if main { (ACCENT, ON_ACCENT) } else { (CARD_HI, TEXT) };
    let bg = if r.is_pointer_button_down_on() {
        bg.lerp_to_gamma(Color32::BLACK, 0.15)
    } else if r.hovered() {
        bg.lerp_to_gamma(Color32::WHITE, if main { 0.18 } else { 0.06 })
    } else {
        bg
    };
    ui.painter().rect_filled(r.rect, 24.0, bg);
    ui.painter().text(r.rect.center(), Align2::CENTER_CENTER, text, medium(15.0), c);
    r
}

fn row(ui: &mut Ui, title: &str, sub: &str, tag: impl FnOnce(&egui::Painter, Rect)) -> Response {
    let r = ui.allocate_response(vec2(ui.available_width(), 60.0), Sense::click());
    let g = ui.painter();
    g.rect_filled(r.rect, 18.0, if r.hovered() { CARD_HI } else { CARD });
    tag(g, Rect::from_center_size(pos2(r.rect.left() + 32.0, r.rect.center().y), Vec2::splat(40.0)));
    for (t, f, c, y) in [(title, medium(15.0), TEXT, -10.0), (sub, regular(12.5), FAINT, 10.0)] {
        let mut job = egui::text::LayoutJob::simple_singleline(t.to_string(), f, c);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.rect.width() - 120.0);
        let gal = g.layout_job(job);
        g.galley(pos2(r.rect.left() + 66.0, r.rect.center().y + y - gal.size().y / 2.0), gal, c);
    }
    r
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive();
        self.keys(frame);
        let title = if self.active.is_some() { format!("{} – Lumen Arch", self.title()) } else { "Lumen Arch".into() };
        if self.window != title {
            self.window.clone_from(&title);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        let bar = |m: Margin| Frame::new().fill(BG).inner_margin(m);
        egui::Panel::top("reiter").frame(bar(Margin::symmetric(10, 7))).show_separator_line(false).show(ui, |ui| self.tab_bar(ui, frame));
        let has = self.plan().is_some();
        if has {
            egui::Panel::bottom("status").frame(bar(Margin::symmetric(10, 4))).show_separator_line(false).show(ui, |ui| self.status_bar(ui));
            if let Some(s) = self.side {
                egui::Panel::right("seite")
                    .frame(Frame::new().fill(CARD).inner_margin(14))
                    .default_size(310.0)
                    .size_range(240.0..=560.0)
                    .show_separator_line(false)
                    .show(ui, |ui| self.side_panel(ui, s));
            }
        }
        egui::CentralPanel::no_frame().frame(Frame::new().fill(BG)).show(ui, |ui| {
            if self.active.is_some() {
                self.plan_view(ui);
            } else {
                self.home(ui, frame);
            }
        });
        self.dialogs(&ctx);
        self.show_toast(&ctx);
        self.show_frames(&ctx);
        self.drop_files(&ctx);
    }

    fn on_exit(&mut self) {
        for t in &mut self.tabs {
            if let Body::Plan(p) = &mut t.body {
                let _ = self.store.save(&p.id.clone(), p.collect());
            }
        }
    }
}
