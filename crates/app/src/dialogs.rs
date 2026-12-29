//! Fragen und Auskünfte in kleinen Fenstern.

use crate::app::{App, icon_button, main_button, pill};
use crate::icons;
use crate::plan::Tool;
use crate::store::Entry;
use crate::theme::*;
use eframe::egui::{self, Align, Color32, Context, Key, Layout, RichText, Ui, vec2};
use lumen_arch_core::measure::{Unit, number, parse_length};
use lumen_arch_core::pdf::{Bytes, PdfInfo};

pub struct PdfAsk {
    pub tab: u64,
    pub name: String,
    pub data: Bytes,
    pub info: PdfInfo,
    pub password: String,
    pub preview: Option<egui::TextureHandle>,
    choice: u32,
    custom: String,
    pub under: bool,
}

impl PdfAsk {
    pub fn new(tab: u64, name: String, data: Bytes, info: PdfInfo, password: String) -> PdfAsk {
        let choice = info.scales.first().copied().unwrap_or(if info.scan() { 100 } else { 50 });
        let under = info.scan();
        PdfAsk { tab, name, data, info, password, preview: None, choice, custom: String::new(), under }
    }
    fn own(&self) -> Option<f64> {
        self.custom.trim().replace(',', ".").parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite())
    }
    pub fn scale(&self) -> f64 {
        self.own().unwrap_or(self.choice as f64)
    }
}

pub enum Dialog {
    Pdf(Box<PdfAsk>),
    Password { tab: u64, name: String, data: Bytes, wrong: bool, text: String, fresh: bool },
    Calibrate { raw: f64, text: String, bad: bool, fresh: bool },
    Unit,
    Info { speed: Option<String> },
    About,
    Keys,
    Error(String),
    ClearMarks(usize),
    Remove(Entry),
}

/// Was nach dem Fenster geschieht.
enum Then {
    Stay,
    Close,
}

fn head(ui: &mut Ui, title: &str, sub: &str) {
    ui.label(RichText::new(title).font(wide(20.0)).color(TEXT));
    if !sub.is_empty() {
        ui.add(egui::Label::new(RichText::new(sub).color(FAINT)).wrap());
    }
    ui.add_space(8.0);
}

/// Auswahl in Reihen; gibt den angeklickten Eintrag zurück.
fn chips(ui: &mut Ui, names: &[String], on: Option<usize>, cols: usize) -> Option<usize> {
    let mut hit = None;
    let w = (ui.available_width() - ui.spacing().item_spacing.x * (cols - 1) as f32) / cols as f32;
    for (r, row) in names.chunks(cols).enumerate() {
        ui.horizontal(|ui| {
            for (i, n) in row.iter().enumerate() {
                let k = r * cols + i;
                let sel = on == Some(k);
                let r = ui.add_sized([w, 38.0], egui::Button::new("").frame(false));
                let bg = if sel { ACTIVE } else if r.hovered() { CARD_TOP } else { CARD_HI };
                ui.painter().rect_filled(r.rect, 16.0, bg);
                ui.painter().text(r.rect.center(), egui::Align2::CENTER_CENTER, n, medium(14.5), if sel { ON_ACTIVE } else { DIM });
                if r.clicked() {
                    hit = Some(k);
                }
            }
        });
    }
    hit
}

fn section(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).font(medium(15.0)).color(TEXT));
    ui.add(egui::Label::new(RichText::new(text).size(13.0).color(FAINT)).wrap());
    ui.add_space(4.0);
}

fn pair(ui: &mut Ui, k: &str, v: &str) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(110.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(110.0);
            ui.label(RichText::new(k).color(FAINT));
        });
        ui.add(egui::Label::new(RichText::new(v).color(TEXT)).wrap());
    });
}

/// Zwei Knöpfe am Fuss: links zurück, rechts weiter.
fn buttons(ui: &mut Ui, back: &str, go: &str) -> (bool, bool) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let w = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
        let a = pill(ui, back, vec2(w, 44.0), false).clicked();
        let b = pill(ui, go, vec2(w, 44.0), true).clicked();
        (a, b)
    })
    .inner
}

impl App {
    pub fn dialogs(&mut self, ctx: &Context) {
        let Some(mut d) = self.dialog.take() else { return };
        let width = match &d {
            Dialog::Pdf(_) => 560.0,
            Dialog::Keys => 520.0,
            _ => 440.0,
        };
        let r = egui::Modal::new(egui::Id::unique("fenster"))
            .frame(egui::Frame::new().fill(CARD).corner_radius(24).inner_margin(24).stroke(egui::Stroke::new(1.0, CARD_TOP)))
            .backdrop_color(Color32::from_black_alpha(150))
            .show(ctx, |ui| {
                ui.set_width(width);
                self.dialog_body(ui, &mut d)
            });
        let away = r.should_close();
        if matches!(r.inner, Then::Close) {
            return;
        }
        if away {
            // Esc oder Klick daneben; ein abgebrochenes PDF schliesst seinen Reiter
            match d {
                Dialog::Pdf(a) => self.close_tab(a.tab),
                Dialog::Password { tab, .. } => self.close_tab(tab),
                _ => {}
            }
            return;
        }
        if self.dialog.is_none() {
            self.dialog = Some(d);
        }
    }

    fn dialog_body(&mut self, ui: &mut Ui, d: &mut Dialog) -> Then {
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        match d {
            Dialog::Pdf(a) => return self.pdf_body(ui, a, enter),
            Dialog::Password { tab, name, data, wrong, text, fresh } => {
                head(ui, "PDF ist geschützt", if *wrong { "Das Passwort stimmt nicht." } else { "Zum Umwandeln braucht es das Passwort." });
                let e = ui.add(egui::TextEdit::singleline(text).password(true).hint_text("Passwort").desired_width(f32::INFINITY).margin(vec2(12.0, 10.0)));
                if std::mem::take(fresh) {
                    e.request_focus();
                }
                let (back, go) = buttons(ui, "Abbrechen", "Öffnen");
                if back {
                    self.close_tab(*tab);
                    return Then::Close;
                }
                if (go || enter) && !text.is_empty() {
                    self.inspect_pdf(*tab, name.clone(), data.clone(), 1, text.clone());
                    return Then::Close;
                }
            }
            Dialog::Calibrate { raw, text, bad, fresh } => {
                let Some(p) = self.plan() else { return Then::Close };
                let ruler = p.ruler;
                let unit = if ruler.mm(*raw) >= 1000.0 { Unit::M } else { Unit::Mm };
                head(ui, "Wie lang ist die Strecke wirklich?", &format!("Gemessen: {}", ruler.len(*raw)));
                let hint = if unit == Unit::M { "z. B. 4.70 m" } else { "z. B. 900 mm" };
                let e = ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY).margin(vec2(12.0, 10.0)));
                if std::mem::take(fresh) {
                    e.request_focus();
                }
                ui.add_space(4.0);
                let (t, c) = if *bad {
                    ("Bitte eine Länge eingeben, z. B. 4.70 m".to_string(), WARN)
                } else {
                    (format!("Ohne Angabe gilt {}. Auch „470 cm“ geht.", if unit == Unit::M { "Meter" } else { "Millimeter" }), FAINT)
                };
                ui.label(RichText::new(t).size(13.0).color(c));
                let (back, go) = buttons(ui, "Abbrechen", "Übernehmen");
                if back {
                    return Then::Close;
                }
                if go || enter {
                    let base = *raw * ruler.mm_per_unit;
                    match parse_length(text, unit).filter(|_| base > 0.0) {
                        Some(real) => {
                            p.ruler.factor = real / base;
                            self.keep();
                            self.toast("Kalibriert. Alle Messungen sind angepasst.");
                            return Then::Close;
                        }
                        None => *bad = true,
                    }
                }
            }
            Dialog::Unit => return self.unit_body(ui),
            Dialog::Info { speed } => {
                let title = self.title();
                let painter = self.painter.clone();
                let gpu = self.render.adapter.get_info();
                let Some(p) = self.plan() else { return Then::Close };
                head(ui, &title, "");
                let version = if p.file.version.is_empty() { String::new() } else { format!(" (AutoCAD {})", p.file.version) };
                pair(ui, "Format", &format!("{}{version}", p.kind));
                pair(ui, "Ansicht", &p.scene.name);
                pair(ui, "Grösse", &p.size_text());
                pair(ui, "Einheit", p.unit_text().trim_start_matches("Einheit "));
                pair(ui, "Elemente", &number(p.scene.prims.len() as f64, 0, 0));
                pair(ui, "Ebenen", &p.scene.layers.iter().filter(|l| l.count > 0).count().to_string());
                pair(ui, "Grafik", &format!("{} ({:?})", gpu.name, gpu.backend));
                if let Some(s) = speed {
                    pair(ui, "Tempo", s);
                }
                if !p.scene.skipped.is_empty() {
                    ui.add_space(8.0);
                    let l: Vec<String> = p.scene.skipped.iter().map(|(k, n)| format!("{n} × {k}")).collect();
                    ui.add(egui::Label::new(RichText::new(format!("Nicht dargestellt: {}", l.join(", "))).color(WARN)).wrap());
                }
                let (test, close) = buttons(ui, "Tempo messen", "Schliessen");
                if test {
                    *speed = Some(p.speed(&painter));
                }
                if close {
                    return Then::Close;
                }
            }
            Dialog::About => {
                head(ui, "Lumen Arch", &format!("Version {} für Windows", env!("CARGO_PKG_VERSION")));
                ui.add(egui::Label::new(RichText::new("Öffnet und misst Pläne in DWG, DXF und PDF. Das Programm geht nie ins Internet; Messungen und umgewandelte PDFs liegen nur auf diesem Computer im Ordner %APPDATA%\\Lumen Arch.").color(DIM)).wrap());
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new("Liest mit acadrust (MPL-2.0, mit einer Korrektur; Quelltext im Projekt github.com/Brgic/Lumen_Arch_Windows) und hayro (Apache-2.0 oder MIT). Zeichnet mit wgpu und egui (Apache-2.0 oder MIT). Schrift Roboto Flex (OFL).").size(12.5).color(FAINT)).wrap());
                ui.add_space(14.0);
                if main_button(ui, "Schliessen", ui.available_width()).clicked() || enter {
                    return Then::Close;
                }
            }
            Dialog::Keys => {
                head(ui, "Bedienung", "");
                egui::Grid::new("tasten").num_columns(2).spacing([22.0, 5.0]).show(ui, |ui| {
                    for (k, t) in [
                        ("Mausrad", "Zoomen, der Punkt unter dem Zeiger bleibt stehen"),
                        ("Mittlere Taste", "Verschieben; Doppelklick zeigt den ganzen Plan"),
                        ("Linke Taste", "Punkt setzen; mit Ziehen verschieben"),
                        ("Rechte Taste, Enter", "Kette oder Fläche fertig"),
                        ("Esc", "Messung abbrechen, dann zurück zur Ansicht"),
                        ("Rücktaste, Strg+Z", "Letzten Punkt oder letzte Messung zurück"),
                        ("V  D  K  F  W  O", "Ansicht, Distanz, Kette, Fläche, Winkel, Objekt"),
                        ("P oder F3", "Punktfang ein und aus"),
                        ("R oder F8", "Nur waagrecht oder senkrecht; kurz: Umschalt halten"),
                        ("Pos1", "Ganzen Plan zeigen"),
                        ("E, M", "Ebenen, Messungen"),
                        ("H", "Heller oder dunkler Hintergrund"),
                        ("Strg+O, Strg+S", "Plan öffnen, als DXF speichern"),
                        ("Strg+C", "Messungen als Text kopieren"),
                        ("Strg+Tab, Strg+W", "Nächster Reiter, Reiter schliessen"),
                        ("F12", "Bilder pro Sekunde anzeigen"),
                    ] {
                        ui.label(RichText::new(k).font(medium(13.5)).color(ACCENT));
                        ui.label(RichText::new(t).size(13.5).color(DIM));
                        ui.end_row();
                    }
                });
                ui.add_space(14.0);
                if main_button(ui, "Schliessen", ui.available_width()).clicked() || enter {
                    return Then::Close;
                }
            }
            Dialog::Error(t) => {
                head(ui, "Das hat nicht geklappt", "");
                ui.add(egui::Label::new(RichText::new(t.as_str()).color(DIM)).wrap());
                ui.add_space(14.0);
                if main_button(ui, "Schliessen", ui.available_width()).clicked() || enter {
                    return Then::Close;
                }
            }
            Dialog::ClearMarks(n) => {
                head(ui, "Alle Messungen löschen?", &format!("{} in dieser Ansicht. Das lässt sich nicht rückgängig machen.", if *n == 1 { "1 Messung".into() } else { format!("{n} Messungen") }));
                let (back, go) = buttons(ui, "Abbrechen", "Löschen");
                if go {
                    if let Some(p) = self.plan() {
                        p.marks.clear();
                    }
                    self.keep();
                }
                if back || go {
                    return Then::Close;
                }
            }
            Dialog::Remove(e) => {
                let own = e.source.as_os_str().is_empty();
                let t = if own { "Der umgewandelte Plan und seine Messungen werden gelöscht. Dein PDF bleibt." } else { "Die Messungen zu diesem Plan werden gelöscht. Deine Originaldatei bleibt." };
                head(ui, "Aus der Liste entfernen?", &format!("{}\n{t}", e.title));
                let (back, go) = buttons(ui, "Abbrechen", "Entfernen");
                if go {
                    let open = self.tabs.iter().position(|t| matches!(&t.body, crate::app::Body::Plan(p) if p.id == e.id));
                    if let Some(i) = open {
                        self.close(i);
                    }
                    self.active = None;
                    self.store.remove(&e.id);
                    self.recent = self.store.list();
                }
                if back || go {
                    return Then::Close;
                }
            }
        }
        Then::Stay
    }

    fn pdf_body(&mut self, ui: &mut Ui, a: &mut PdfAsk, enter: bool) -> Then {
        head(ui, "PDF in DXF umwandeln", &a.name);
        if let Some(t) = &a.preview {
            let s = t.resolution_vec2();
            let k = (ui.available_width() / s.x).min(230.0 / s.y);
            ui.vertical_centered(|ui| ui.add(egui::Image::new((t.id(), s * k)).corner_radius(10)));
            ui.add_space(6.0);
        }
        let mut page = None;
        if a.info.pages > 1 {
            ui.horizontal(|ui| {
                let (n, of) = (a.info.page, a.info.pages);
                if ui.add_enabled(n > 1, egui::Button::new("Zurück").min_size(vec2(0.0, 34.0))).clicked() {
                    page = Some(n - 1);
                }
                let mut v = n;
                let r = ui.add(egui::DragValue::new(&mut v).range(1..=of).prefix("Seite ").suffix(format!(" von {of}")).update_while_editing(false));
                if r.changed() && !r.dragged() || r.drag_stopped() {
                    page = Some(v);
                }
                if ui.add_enabled(n < of, egui::Button::new("Weiter").min_size(vec2(0.0, 34.0))).clicked() {
                    page = Some(n + 1);
                }
            });
        }
        let i = &a.info;
        let (text, c) = if i.scan() {
            (format!("{} · Diese Seite ist ein Scan ohne Linien. Sie wird als Bild hinterlegt: Messen geht, Punkte fangen nicht.", i.sheet()), WARN)
        } else {
            (format!("{} · {} Vektorobjekte, {} Buchstaben", i.sheet(), number(i.paths as f64, 0, 0), number(i.letters as f64, 0, 0)), DIM)
        };
        ui.add(egui::Label::new(RichText::new(text).color(c)).wrap());
        section(ui, "Massstab des Plans", &if let Some(s) = i.scales.first() {
            format!("Im Plan steht 1:{s}. Stimmt er nicht genau, kannst du nachher an einem bekannten Mass kalibrieren.")
        } else {
            "Im Plan wurde kein Massstab gefunden. Stimmt er nicht genau, kannst du nachher an einem bekannten Mass kalibrieren.".into()
        });
        let mut opts: Vec<u32> = i.scales.iter().copied().take(2).collect();
        for s in [20, 50, 100, 200, 1] {
            if !opts.contains(&s) {
                opts.push(s);
            }
        }
        opts.truncate(6);
        let on = if a.own().is_some() { None } else { opts.iter().position(|o| *o == a.choice) };
        if let Some(k) = chips(ui, &opts.iter().map(|o| format!("1:{o}")).collect::<Vec<_>>(), on, 6) {
            a.choice = opts[k];
            a.custom.clear();
        }
        ui.add_space(4.0);
        ui.add(egui::TextEdit::singleline(&mut a.custom).hint_text("Eigener Massstab, z. B. 75").desired_width(f32::INFINITY).margin(vec2(12.0, 9.0)));
        if !a.info.scan() {
            ui.add_space(6.0);
            let v = &mut ui.visuals_mut().widgets;
            for w in [&mut v.inactive, &mut v.hovered] {
                (w.bg_fill, w.bg_stroke) = (CARD_TOP, egui::Stroke::new(1.0, FAINT));
            }
            ui.checkbox(&mut a.under, "PDF als Bild hinterlegen (zum Vergleichen oder wenn der Plan Bilder enthält)");
        }
        if let Some(n) = page {
            self.inspect_pdf(a.tab, a.name.clone(), a.data.clone(), n, a.password.clone());
            return Then::Close;
        }
        let (back, go) = buttons(ui, "Abbrechen", "Umwandeln und öffnen");
        if back {
            self.close_tab(a.tab);
            return Then::Close;
        }
        if go || enter {
            let info = std::mem::take(&mut a.info);
            self.convert_pdf(PdfAsk {
                tab: a.tab,
                name: std::mem::take(&mut a.name),
                data: a.data.clone(),
                info,
                password: std::mem::take(&mut a.password),
                preview: None,
                choice: a.choice,
                custom: std::mem::take(&mut a.custom),
                under: a.under,
            });
            return Then::Close;
        }
        Then::Stay
    }

    fn unit_body(&mut self, ui: &mut Ui) -> Then {
        let Some(p) = self.plan() else { return Then::Close };
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Einheit und Massstab").font(wide(20.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| icon_button(ui, icons::CLOSE, "Schliessen", false)).inner
        })
        .inner
        .clicked()
        .then(|| changed = true);
        if changed {
            return Then::Close;
        }
        section(
            ui,
            "Eine Einheit in der Zeichnung ist",
            if p.scene.guessed {
                "Die Datei nennt keine brauchbare Einheit. Aus der Plangrösse geschätzt, bitte an einem Mass prüfen."
            } else {
                "Steht so in der Datei. Nur ändern, wenn die Masse nicht stimmen."
            },
        );
        let mm = [1.0, 10.0, 1000.0, 25.4];
        let on = mm.iter().position(|m| *m == p.scene.mm_per_unit);
        if let Some(k) = chips(ui, &["mm", "cm", "m", "Zoll"].map(String::from), on, 4) {
            p.state.mm_per_unit = mm[k];
            p.scene.mm_per_unit = mm[k];
            p.ruler.mm_per_unit = mm[k];
            p.scene.guessed = false;
            changed = true;
        }
        section(ui, "Masse anzeigen in", "Auto: unter einem Meter in mm, darüber in m");
        let units = [Unit::Auto, Unit::Mm, Unit::Cm, Unit::M];
        if let Some(k) = chips(ui, &["Auto", "mm", "cm", "m"].map(String::from), units.iter().position(|u| *u == p.ruler.unit), 4) {
            p.ruler.unit = units[k];
            changed = true;
        }
        let cal = p.ruler.calibrated();
        section(ui, "Kalibrieren", &if cal {
            format!("Alle Masse werden mit {} multipliziert.", number(p.ruler.factor, 0, 5))
        } else {
            "Miss eine Strecke, deren echte Länge du kennst, und gib sie ein. Nützlich bei verkleinert gedruckten PDFs und Scans.".into()
        });
        let start = main_button(ui, "Bekannte Strecke messen", ui.available_width()).clicked();
        if cal {
            ui.add_space(4.0);
            if pill(ui, "Kalibrierung aufheben", vec2(ui.available_width(), 42.0), false).clicked() {
                p.ruler.factor = 1.0;
                changed = true;
            }
        }
        if changed {
            self.keep();
        }
        if start {
            self.use_tool(Tool::Calibrate);
            return Then::Close;
        }
        Then::Stay
    }
}
