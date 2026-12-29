//! Ein geöffneter Plan: Ansicht, Punktfang, Messungen und das Zeichnen darüber.

use crate::store::State;
use crate::theme::{self, *};
use eframe::egui::{self, Align2, Color32, CursorIcon, MouseWheelUnit, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use lumen_arch_core::cadfile::CadFile;
use lumen_arch_core::geom::{Box2, P2, p2};
use lumen_arch_core::measure::{MeasureKind, Measurement, Ruler};
use lumen_arch_core::scene::{Camera, Kind, Scene};
use lumen_arch_core::snap::{self, Index, SnapHit, SnapType};
use lumen_arch_gpu::{Look, Painter, PlanGpu, Target};

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pan,
    Distance,
    Chain,
    Area,
    Angle,
    Info,
    Calibrate,
}

impl Tool {
    pub fn measuring(self) -> bool {
        !matches!(self, Tool::Pan | Tool::Info)
    }
    fn kind(self) -> MeasureKind {
        match self {
            Tool::Chain => MeasureKind::Chain,
            Tool::Area => MeasureKind::Area,
            Tool::Angle => MeasureKind::Angle,
            _ => MeasureKind::Distance,
        }
    }
}

/// Was für alle Pläne gemeinsam gilt.
pub struct Mode {
    pub tool: Tool,
    pub snap: bool,
    pub ortho: bool,
}

/// Womit eine Messung endet.
pub enum Event {
    Changed,
    Calibrate(f64),
}

pub struct Plan {
    pub id: String,
    pub kind: String,
    pub file: Arc<CadFile>,
    /// Ursprüngliche DXF-Datei, damit sie unverändert gespeichert werden kann.
    pub dxf: Option<Arc<Vec<u8>>>,
    /// Name des Planblatts, leer = Modell.
    pub space: String,
    pub scene: Scene,
    pub index: Index,
    pub gpu: PlanGpu,
    pub ruler: Ruler,
    pub state: State,
    pub marks: Vec<Measurement>,
    pub current: Option<Measurement>,
    pub picked: Option<usize>,
    pub missed: bool,
    pub pointer: Option<P2>,
    pub hit: Option<SnapHit>,
    pub cam: Camera,
    fitted: bool,
    /// Zählt Änderungen an den Ebenen.
    layers: u32,
    target: Option<(Target, egui::TextureId)>,
    drawn: Option<(Camera, Look, u32)>,
    moved: Instant,
    /// Rest der laufenden Radbewegung (Logarithmus des Zoomfaktors).
    wheel: f64,
    /// Zeit der Grafikkarte für das letzte Bild in Mikrosekunden.
    pub gpu_time: Arc<AtomicU32>,
    /// Die Grafikkarte zeichnet noch; ihre Zeit steht noch nicht fest.
    drawing: Arc<AtomicBool>,
}

/// Alles, was der Hintergrund für einen Plan vorbereitet.
pub struct Ready {
    pub scene: Scene,
    pub index: Index,
    pub gpu: PlanGpu,
}

fn unit_name(mm: f64) -> String {
    match mm {
        1.0 => "mm".into(),
        10.0 => "cm".into(),
        100.0 => "dm".into(),
        1000.0 => "m".into(),
        1e6 => "km".into(),
        25.4 => "Zoll".into(),
        304.8 => "Fuss".into(),
        _ => format!("{mm:.3} mm"),
    }
}

impl Plan {
    pub fn new(id: String, kind: String, file: Arc<CadFile>, dxf: Option<Arc<Vec<u8>>>, state: State, space: String, r: Ready) -> Plan {
        let mut p = Plan {
            id,
            kind,
            file,
            dxf,
            space: String::new(),
            scene: r.scene,
            index: r.index,
            gpu: r.gpu,
            ruler: Ruler { factor: state.factor, unit: state.unit, ..Ruler::default() },
            state,
            marks: Vec::new(),
            current: None,
            picked: None,
            missed: false,
            pointer: None,
            hit: None,
            cam: Camera::default(),
            fitted: false,
            layers: 0,
            target: None,
            drawn: None,
            moved: Instant::now(),
            wheel: 0.0,
            gpu_time: Arc::default(),
            drawing: Arc::default(),
        };
        p.enter(space);
        p
    }

    /// Wechselt zu einem anderen Planblatt.
    pub fn show(&mut self, space: String, r: Ready) {
        self.collect();
        (self.scene, self.index, self.gpu) = (r.scene, r.index, r.gpu);
        self.enter(space);
    }

    fn enter(&mut self, space: String) {
        if self.state.mm_per_unit > 0.0 {
            self.scene.mm_per_unit = self.state.mm_per_unit;
            self.scene.guessed = false;
        }
        if self.scene.mm_per_unit <= 0.0 {
            self.scene.mm_per_unit = 1.0;
        }
        self.ruler.mm_per_unit = self.scene.mm_per_unit;
        self.marks = self.state.marks.iter().filter(|m| m.0 == space).map(|m| m.1.clone()).collect();
        self.space = space;
        self.current = None;
        self.picked = None;
        self.hit = None;
        self.fitted = false;
        self.drawn = None;
    }

    /// Übernimmt die Messungen dieser Ansicht in den gespeicherten Zustand.
    pub fn collect(&mut self) -> &State {
        self.state.marks.retain(|m| m.0 != self.space);
        self.state.marks.extend(self.marks.iter().map(|m| (self.space.clone(), m.clone())));
        self.state.factor = self.ruler.factor;
        self.state.unit = self.ruler.unit;
        &self.state
    }

    pub fn unit_text(&self) -> String {
        let mut s = format!("Einheit {}", unit_name(self.scene.mm_per_unit));
        if self.scene.guessed {
            s += " (geschätzt)";
        }
        if self.ruler.calibrated() {
            s += " · kalibriert";
        }
        s
    }

    pub fn unit_doubtful(&self) -> bool {
        self.scene.guessed && !self.ruler.calibrated()
    }

    pub fn fit(&mut self) {
        self.fitted = false;
    }

    pub fn layers_changed(&mut self) {
        self.layers += 1;
    }

    /// Esc: bricht die laufende Messung ab. False, wenn nichts lief.
    pub fn cancel(&mut self) -> bool {
        self.missed = false;
        self.current.take().is_some() | self.picked.take().is_some()
    }

    pub fn undo(&mut self) -> bool {
        if let Some(c) = &mut self.current {
            c.pts.pop();
            if c.pts.is_empty() {
                self.current = None;
            }
            return false;
        }
        self.marks.pop().is_some()
    }

    pub fn finish(&mut self, tool: Tool) -> Option<Event> {
        let mut m = self.current.take().filter(Measurement::valid)?;
        m.scale = self.scene.scale_at(&m.pts);
        if tool == Tool::Calibrate {
            return Some(Event::Calibrate(m.length()));
        }
        self.marks.push(m);
        Some(Event::Changed)
    }

    fn commit(&mut self, tool: Tool, close: f64) -> Option<Event> {
        let p = self.hit?.p;
        let same = 1.0 / self.cam.k;
        let c = self.current.get_or_insert_with(|| Measurement::new(tool.kind()));
        if c.pts.last().is_some_and(|l| l.dist(p) < same) {
            return None; // zweimal derselbe Punkt
        }
        // Auf den ersten Punkt geklickt: Fläche schliessen
        if c.kind == MeasureKind::Area && c.pts.len() > 2 && c.pts[0].dist(p) < close / self.cam.k {
            return self.finish(tool);
        }
        c.pts.push(p);
        if c.pts.len() >= c.need() { self.finish(tool) } else { None }
    }

    /// Laufende Messung samt Mausposition.
    pub fn preview(&self, tool: Tool) -> Option<Measurement> {
        if !tool.measuring() {
            return None;
        }
        let mut m = self.current.clone()?;
        if let Some(h) = &self.hit
            && m.pts.len() < m.need()
        {
            m.pts.push(h.p);
        }
        m.scale = self.scene.scale_at(&m.pts);
        Some(m)
    }

    fn track(&mut self, raw: P2, mode: &Mode, ortho: bool, reach: f64) {
        let from = self.current.as_ref().and_then(|c| c.pts.last().copied());
        let own = self.marks.iter().chain(&self.current).flat_map(|m| m.pts.iter().copied());
        let mut h = if mode.snap {
            snap::find(&self.scene, &self.index, raw, reach, own)
        } else {
            SnapHit { p: raw, kind: SnapType::None }
        };
        if ortho && let Some(f) = from {
            // nur waagrecht oder senkrecht zum letzten Punkt
            h.p = if (raw.x - f.x).abs() >= (raw.y - f.y).abs() { p2(h.p.x, f.y) } else { p2(f.x, h.p.y) };
        }
        self.hit = Some(h);
    }

    /// Plan mit Maus und Rad; gibt zurück, was dabei fertig wurde.
    pub fn canvas(&mut self, ui: &mut Ui, mode: &Mode, painter: &Painter, render: &eframe::egui_wgpu::RenderState) -> Option<Event> {
        let ppp = ui.ctx().pixels_per_point();
        let full = ui.available_rect_before_wrap();
        // Auf ganze Bildpunkte legen, sonst wird das Bild unscharf
        let snap = |v: f32| (v * ppp).round() / ppp;
        let rect = Rect::from_min_max(pos2(snap(full.min.x), snap(full.min.y)), pos2(snap(full.max.x), snap(full.max.y)));
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let size = (rect.size() * ppp).round();
        if size.x < 2.0 || size.y < 2.0 {
            return None;
        }
        let (w, h) = (size.x as f64, size.y as f64);
        (self.cam.w, self.cam.h) = (w, h);
        if !self.fitted {
            self.cam = Camera::fit(&self.scene.fit(), w, h, 36.0 * ppp as f64);
            self.fitted = true;
        }
        let before = self.cam;
        let px = |p: Pos2| ((p.x - rect.min.x) as f64 * ppp as f64, (p.y - rect.min.y) as f64 * ppp as f64);

        // ---------------------------------------------------- Verschieben und Zoomen
        let drag = [PointerButton::Middle, PointerButton::Primary].into_iter().any(|b| resp.dragged_by(b));
        if drag {
            let d = resp.drag_delta() * ppp;
            self.cam.x -= d.x as f64 / self.cam.k;
            self.cam.y += d.y as f64 / self.cam.k;
        }
        if resp.double_clicked_by(PointerButton::Middle) {
            self.fitted = false;
        }
        let over = resp.hover_pos();
        if let Some(p) = over {
            // Eine Raste am Rad zoomt um ein Viertel, über wenige Bilder verteilt; Touchpads melden Bildpunkte
            let mut log = 0.0;
            let dt = ui.input(|i| {
                for e in &i.events {
                    match e {
                        egui::Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. } => log += delta.y as f64 * 0.0045,
                        egui::Event::MouseWheel { delta, .. } => self.wheel += delta.y as f64 * 1.25f64.ln(),
                        egui::Event::Zoom(z) => log += (*z as f64).ln(),
                        _ => {}
                    }
                }
                i.stable_dt.min(0.1) as f64
            });
            if self.wheel != 0.0 {
                let part = if self.wheel.abs() < 0.004 { self.wheel } else { self.wheel * (1.0 - (-dt / 0.035).exp()) };
                self.wheel -= part;
                log += part;
                ui.ctx().request_repaint();
            }
            let k = log.exp();
            if log != 0.0 {
                let fit = Camera::fit(&self.scene.extents, w, h, 0.0).k;
                let (x, y) = px(p);
                self.cam.zoom(k, x, y, fit / 20.0, fit * 1e5);
            }
        }
        if self.cam != before {
            self.moved = Instant::now();
        }

        // ---------------------------------------------------- Werkzeuge
        let mut event = None;
        let dp = ppp as f64;
        self.pointer = over.map(|p| {
            let (x, y) = px(p);
            self.cam.world(x, y)
        });
        self.hit = None;
        if let Some(raw) = self.pointer {
            if mode.tool.measuring() && !drag {
                let shift = ui.input(|i| i.modifiers.shift);
                self.track(raw, mode, mode.ortho != shift, 14.0 * dp / self.cam.k);
            }
            if resp.clicked() {
                if mode.tool.measuring() {
                    event = self.commit(mode.tool, 10.0 * dp);
                } else if mode.tool == Tool::Info {
                    self.picked = snap::pick(&self.scene, &self.index, raw, 8.0 * dp / self.cam.k);
                    self.missed = self.picked.is_none();
                }
            }
            if resp.secondary_clicked() && mode.tool.measuring() {
                event = self.finish(mode.tool);
            }
        }
        let cursor = if drag {
            CursorIcon::Grabbing
        } else if mode.tool.measuring() {
            CursorIcon::Crosshair
        } else if mode.tool == Tool::Info {
            CursorIcon::PointingHand
        } else {
            CursorIcon::Default
        };
        if over.is_some() {
            ui.ctx().set_cursor_icon(cursor);
        }

        self.paint(ui, rect, ppp, mode, painter, render);
        event
    }

    fn paint(&mut self, ui: &mut Ui, rect: Rect, ppp: f32, mode: &Mode, painter: &Painter, render: &eframe::egui_wgpu::RenderState) {
        let look = Look { dark: !self.state.light, weights: self.state.weights, dp: ppp };
        let want = (self.cam, look, self.layers);
        let (w, h) = (self.cam.w as u32, self.cam.h as u32);
        if self.target.as_ref().is_none_or(|t| t.0.size != (w, h)) {
            let t = painter.target(w, h);
            let mut r = render.renderer.write();
            use lumen_arch_gpu::wgpu::FilterMode::Linear;
            let id = match self.target.take() {
                Some((_, id)) => {
                    r.update_egui_texture_from_wgpu_texture(&render.device, &t.view, Linear, id);
                    id
                }
                None => r.register_native_texture(&render.device, &t.view, Linear),
            };
            self.target = Some((t, id));
            self.drawn = None;
        }
        let g = ui.painter_at(rect);
        let back = if look.dark { Color32::from_rgb(11, 14, 16) } else { Color32::WHITE };
        g.rect_filled(rect, 0.0, back);
        // Ohne Nachfragen käme die Zeit erst mit dem nächsten Bild an, samt der Pause dazwischen
        painter.poll();
        if let Some((t, id)) = &self.target {
            // Neu gezeichnet wird nur, wenn sich etwas geändert hat. Ist die Grafik langsam (z. B. Fernzugriff),
            // wandert beim Bewegen zuerst das alte Bild mit und das neue folgt, sobald die Maus kurz ruht.
            let slow = self.gpu_time.load(Ordering::Relaxed) > 70_000;
            let same = self.drawn.is_some_and(|d| (d.1, d.2) == (want.1, want.2));
            let wait = slow && same && self.moved.elapsed().as_millis() < 120;
            if self.drawn != Some(want) && !wait {
                if self.drawn.is_none_or(|d| d.2 != want.2) {
                    painter.set_layers(&self.gpu, &self.scene);
                }
                let start = Instant::now();
                painter.draw(&mut self.gpu, &self.scene, &self.cam, &look, t);
                let (time, busy) = (self.gpu_time.clone(), self.drawing.clone());
                busy.store(true, Ordering::Relaxed);
                painter.when_done(move || {
                    time.store(start.elapsed().as_micros().min(u32::MAX as u128) as u32, Ordering::Relaxed);
                    busy.store(false, Ordering::Relaxed);
                });
                self.drawn = Some(want);
            } else if wait {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
            }
            let old = self.drawn.map_or(self.cam, |d| d.0);
            let place = if old == self.cam {
                rect
            } else {
                let (a, b) = (self.cam.screen(old.world(0.0, 0.0)), self.cam.screen(old.world(old.w, old.h)));
                let at = |p: P2| rect.min + vec2(p.x as f32, p.y as f32) / ppp;
                Rect::from_two_pos(at(a), at(b))
            };
            g.image(*id, place, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
        if self.drawing.load(Ordering::Relaxed) {
            ui.ctx().request_repaint();
        }
        self.overlay(&g, rect, ppp, mode);
    }

    // ------------------------------------------------------------ Messungen und Hinweise über dem Plan

    fn overlay(&self, g: &egui::Painter, rect: Rect, ppp: f32, mode: &Mode) {
        let to = |p: P2| {
            let q = self.cam.screen(p);
            // sehr weit entfernte Punkte begrenzen, damit f32 genügt
            rect.min + vec2((q.x / ppp as f64).clamp(-1e5, 1e5) as f32, (q.y / ppp as f64).clamp(-1e5, 1e5) as f32)
        };
        let dark = !self.state.light;
        let (accent, warn) = if dark { (ACCENT, WARN) } else { (ACCENT_LIGHT, WARN_LIGHT) };
        if let Some(i) = self.picked {
            self.highlight(g, i, warn, &to);
        }
        let mut pills = Vec::new();
        for m in &self.marks {
            self.mark(g, m, accent, &to, &mut pills);
        }
        if let Some(m) = self.preview(mode.tool) {
            self.mark(g, &m, warn, &to, &mut pills);
        }
        for (at, text, color) in pills {
            pill(g, at, &text, color); // Zahlen immer zuoberst
        }
        if let Some(h) = &self.hit {
            marker(g, to(h.p), h.kind, warn);
        }
        self.scale_bar(g, rect, ppp, dark);
    }

    fn mark(&self, g: &egui::Painter, m: &Measurement, color: Color32, to: &impl Fn(P2) -> Pos2, pills: &mut Vec<(Pos2, String, Color32)>) {
        let pts: Vec<Pos2> = m.pts.iter().map(|p| to(*p)).collect();
        let Some(last) = pts.last().copied() else { return };
        let line = Stroke::new(2.0, color);
        if m.kind == MeasureKind::Area && pts.len() > 2 {
            fill(g, &pts, color.gamma_multiply(0.18));
            g.add(Shape::closed_line(pts.clone(), line));
        } else {
            g.add(Shape::line(pts.clone(), line));
        }
        for p in &pts {
            g.circle_filled(*p, 3.5, color);
        }
        if !m.valid() {
            return;
        }
        let text = m.main(&self.ruler);
        let at = match m.kind {
            MeasureKind::Angle => {
                let (u, v) = (pts[0] - pts[1], pts[2] - pts[1]);
                let (a, b) = (u.angle(), v.angle());
                let d = (b - a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                let r = 36f32.min(u.length().min(v.length()) * 0.8);
                let arc = (0..=32).map(|i| pts[1] + Vec2::angled(a + d * i as f32 / 32.0) * r).collect();
                g.add(Shape::line(arc, line));
                pts[1] + Vec2::angled(a + d / 2.0) * (r + 28.0)
            }
            MeasureKind::Distance => {
                let mid = pts[0] + (pts[1] - pts[0]) / 2.0;
                if pts[0].distance(pts[1]) < 90.0 { mid - vec2(0.0, 24.0) } else { mid } // kurzes Mass nicht verdecken
            }
            MeasureKind::Chain => last - vec2(0.0, 22.0),
            MeasureKind::Area => {
                let s = pts.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2());
                (s / pts.len() as f32).to_pos2()
            }
        };
        pills.push((at, text, color));
    }

    fn highlight(&self, g: &egui::Painter, i: usize, color: Color32, to: &impl Fn(P2) -> Pos2) {
        let p = &self.scene.prims[i];
        let line = Stroke::new(3.0, color);
        if p.kind == Kind::Text {
            let r = Rect::from_two_pos(to(p2(p.bbox.x0, p.bbox.y1)), to(p2(p.bbox.x1, p.bbox.y0)));
            g.rect_stroke(r, 2.0, line, StrokeKind::Outside);
            return;
        }
        if p.kind == Kind::Arc {
            let l: Vec<Pos2> = p.flatten(720).into_iter().map(to).collect();
            g.add(Shape::line(l, line));
            return;
        }
        for r in p.rings() {
            let l: Vec<Pos2> = r.iter().map(|q| to(*q)).collect();
            if l.len() == 1 {
                g.circle_stroke(l[0], 6.0, line);
            } else {
                g.add(if p.is_ring() { Shape::closed_line(l, line) } else { Shape::line(l, line) });
            }
        }
    }

    fn scale_bar(&self, g: &egui::Painter, rect: Rect, ppp: f32, dark: bool) {
        let k = if self.scene.paper { self.scene.scale_at(&[p2(self.cam.x, self.cam.y)]) } else { 1.0 };
        let mm = self.ruler.mm(1.0 / k) / self.cam.k * ppp as f64; // Millimeter pro logischem Punkt
        if !(mm > 0.0) || !mm.is_finite() {
            return;
        }
        let want = mm * 90.0;
        let p = 10f64.powf(want.log10().floor());
        let n = want / p;
        let len = if n >= 5.0 { 5.0 } else if n >= 2.0 { 2.0 } else { 1.0 } * p;
        let w = (len / mm) as f32;
        let a = pos2(rect.max.x - 20.0 - w, rect.max.y - 16.0);
        let color = if dark { DIM } else { Color32::from_rgb(0x45, 0x5A, 0x60) };
        let line = Stroke::new(1.5, color);
        g.line_segment([a, a + vec2(w, 0.0)], line);
        g.line_segment([a - vec2(0.0, 5.0), a], line);
        g.line_segment([a + vec2(w, -5.0), a + vec2(w, 0.0)], line);
        let number = |v: f64| lumen_arch_core::measure::number(v, 0, 4);
        let text = if len >= 1000.0 {
            number(len / 1000.0) + " m"
        } else if len >= 10.0 {
            number(len / 10.0) + " cm"
        } else {
            number(len) + " mm"
        };
        g.text(a + vec2(w / 2.0, -6.0), Align2::CENTER_BOTTOM, text, theme::regular(12.5), color);
    }

    /// Grösse des Plans für die Auskunft.
    pub fn size_text(&self) -> String {
        let k = if self.scene.paper { self.scene.scale_at(&[]) } else { 1.0 };
        let e: Box2 = self.scene.extents;
        format!("{} × {}", self.ruler.len(e.w() / k), self.ruler.len(e.h() / k))
    }

    /// Zeichnet drei Sekunden lang so schnell wie möglich, ohne auf den Bildschirm zu warten.
    pub fn speed(&mut self, painter: &Painter) -> String {
        let Some((t, _)) = &self.target else { return String::new() };
        let look = Look { dark: true, weights: self.state.weights, dp: 1.0 };
        let fit = Camera::fit(&self.scene.extents, self.cam.w, self.cam.h, 20.0);
        let mut out = Vec::new();
        for (name, zoom) in [("ganzer Plan", 1.0), ("5-fach", 5.0)] {
            let start = Instant::now();
            let mut n = 0u32;
            while start.elapsed().as_secs_f64() < 1.5 {
                let mut v = fit;
                v.k *= zoom;
                v.x += (n as f64 * 0.1).sin() * self.scene.extents.w() * 0.2;
                painter.draw(&mut self.gpu, &self.scene, &v, &look, t);
                painter.wait();
                n += 1;
            }
            out.push(format!("{name} {:.0} Bilder/s", n as f64 / start.elapsed().as_secs_f64()));
        }
        self.drawn = None;
        out.join(", ")
    }

    pub fn release(&mut self, render: &eframe::egui_wgpu::RenderState) {
        if let Some((_, id)) = self.target.take() {
            render.renderer.write().free_texture(&id);
        }
    }
}

/// Füllt auch einspringende Vielecke richtig (egui kann nur konvexe): Zerlegung durch Abschneiden von Ecken.
fn fill(g: &egui::Painter, pts: &[Pos2], color: Color32) {
    let mut mesh = egui::Mesh::default();
    let mut left: Vec<Pos2> = pts.to_vec();
    left.dedup();
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b.x - a.x) as f64 * (c.y - a.y) as f64 - (b.y - a.y) as f64 * (c.x - a.x) as f64;
    let turn = (0..left.len()).map(|i| cross(Pos2::ZERO, left[i], left[(i + 1) % left.len()])).sum::<f64>().signum();
    while left.len() > 2 {
        let n = left.len();
        let ear = (0..n).find(|i| {
            let (a, b, c) = (left[(i + n - 1) % n], left[*i], left[(i + 1) % n]);
            cross(a, b, c) * turn > 0.0
                && !left.iter().any(|p| {
                    *p != a && *p != b && *p != c && cross(a, b, *p) * turn >= 0.0 && cross(b, c, *p) * turn >= 0.0 && cross(c, a, *p) * turn >= 0.0
                })
        });
        let Some(i) = ear else { break }; // überschlagene Form: Rest bleibt ohne Füllung
        let o = mesh.vertices.len() as u32;
        for p in [left[(i + n - 1) % n], left[i], left[(i + 1) % n]] {
            mesh.colored_vertex(p, color);
        }
        mesh.add_triangle(o, o + 1, o + 2);
        left.remove(i);
    }
    g.add(Shape::mesh(mesh));
}

fn pill(g: &egui::Painter, at: Pos2, text: &str, color: Color32) {
    let t = g.layout_no_wrap(text.into(), theme::medium(14.0), TEXT);
    let r = Rect::from_center_size(at, t.size() + vec2(18.0, 8.0));
    g.rect(r, r.height() / 2.0, CARD, Stroke::new(1.0, color), StrokeKind::Middle);
    g.galley(at - t.size() / 2.0, t, TEXT);
}

/// Fangsymbole wie in CAD: Quadrat = Endpunkt, Dreieck = Mitte, Kreis = Zentrum, Kreuz = Schnittpunkt.
fn marker(g: &egui::Painter, p: Pos2, t: SnapType, color: Color32) {
    let s = 7.0;
    let line = Stroke::new(2.2, color);
    let at = |x: f32, y: f32| p + vec2(x * s, y * s);
    let ring = |v: Vec<Pos2>| {
        g.add(Shape::closed_line(v, line));
    };
    match t {
        SnapType::End => ring(vec![at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)]),
        SnapType::Mid => ring(vec![at(0.0, -1.0), at(1.0, 0.8), at(-1.0, 0.8)]),
        SnapType::Center => {
            g.circle_stroke(p, s, line);
        }
        SnapType::Quadrant => ring(vec![at(0.0, -1.0), at(1.0, 0.0), at(0.0, 1.0), at(-1.0, 0.0)]),
        SnapType::Cross => {
            g.line_segment([at(-1.0, -1.0), at(1.0, 1.0)], line);
            g.line_segment([at(1.0, -1.0), at(-1.0, 1.0)], line);
        }
        SnapType::Near => ring(vec![at(-1.0, -1.0), at(1.0, -1.0), at(-1.0, 1.0), at(1.0, 1.0)]),
        SnapType::None => {
            g.circle_filled(p, 2.0, color);
        }
    }
    if !matches!(t, SnapType::None) {
        let text = g.layout_no_wrap(t.label().into(), theme::regular(12.5), TEXT);
        let r = Rect::from_min_size(p + vec2(14.0, 12.0), text.size() + vec2(12.0, 6.0));
        g.rect_filled(r, 8.0, CARD.gamma_multiply(0.92));
        g.galley(r.min + vec2(6.0, 3.0), text, TEXT);
    }
}

