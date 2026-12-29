//! Übernommen aus tests/Check/SelfTest.cs der Android-App, ergänzt um Prüfungen für die Windows-Version.

use acadrust::entities::*;
use acadrust::tables::BlockRecord;
use acadrust::types::{Handle, Vector3};
use acadrust::{CadDocument, DwgWriter, DxfVersion, DxfWriter};
use lumen_arch_core::cadfile::{CadFile, FileKind, detect};
use lumen_arch_core::geom::*;
use lumen_arch_core::measure::*;
use lumen_arch_core::pdf::{self, PdfError, TextLine, find_scales};
use lumen_arch_core::scene::*;
use lumen_arch_core::snap::{self, Index, SnapType};
use lumen_arch_core::{DEMO, cadtext};
use std::f64::consts::{FRAC_PI_2, PI};
use std::path::PathBuf;
use std::sync::Arc as Shared;

#[track_caller]
fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} statt {b}");
}

fn v3(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3 { x, y, z }
}

/// Schreibt die Zeichnung und liest sie wieder ein.
fn round(d: &CadDocument, dwg: bool) -> CadFile {
    let data = if dwg { DwgWriter::write_to_vec(d).unwrap() } else { DxfWriter::new(d).write_to_vec().unwrap() };
    assert_eq!(detect(&data), if dwg { FileKind::Dwg } else { FileKind::Dxf });
    CadFile::read(data).unwrap()
}

fn layer_name<'a>(s: &'a Scene, p: &Prim) -> &'a str {
    &s.layers[p.layer as usize].name
}

#[test]
fn geometrie() {
    let sq = [p2(2600000.0, 1200000.0), p2(2600004.0, 1200000.0), p2(2600004.0, 1200003.0), p2(2600000.0, 1200003.0)];
    near(area(&sq), 12.0, 1e-9, "Fläche mit Landeskoordinaten");
    near(length(&sq, true), 14.0, 1e-9, "Umfang");
    let k = bulge_arc(p2(0.0, 0.0), p2(2.0, 0.0), 1.0).unwrap();
    near(k.c.x, 1.0, 1e-12, "Bulge Mitte");
    near(k.r, 1.0, 1e-12, "Bulge Radius");
    near(k.sweep, PI, 1e-12, "Bulge Winkel");
    let mut l = Vec::new();
    add_bulge(&mut l, p2(0.0, 0.0), p2(2.0, 0.0), 1.0);
    assert!(l.iter().any(|p| p.y < -0.99), "positive Ausbuchtung läuft gegen den Uhrzeigersinn (unten herum)");
    let w = Measurement { kind: MeasureKind::Angle, pts: vec![p2(1.0, 0.0), p2(0.0, 0.0), p2(0.0, 5.0)], scale: 1.0 };
    near(w.angle(), FRAC_PI_2, 1e-12, "Winkel");
    let c = clip_segment(&Box2::new(0.0, 0.0, 10.0, 10.0), p2(-10.0, 5.0), p2(20.0, 5.0)).unwrap();
    assert_eq!((c.0.x, c.1.x), (0.0, 10.0), "Zuschneiden");
    assert!(clip_segment(&Box2::new(0.0, 0.0, 10.0, 10.0), p2(-10.0, 50.0), p2(20.0, 50.0)).is_none());
}

#[test]
fn texte() {
    assert_eq!(cadtext::plain("%%c50 %%p0.5 45%%d"), "Ø50 ±0.5 45°");
    assert_eq!(cadtext::plain(r"\U+0160umi\U+0107"), "Šumić");
    let r = cadtext::rows(r"{\fArial|b1;\H2x;Titel}\PZeile \C1;rot\P\pxqc;mitte", 100.0, 0.0, 1.0);
    assert!(r.len() == 3 && r[0].runs[0].text == "Titel" && r[0].h == 200.0 && r[1].runs[1].aci == Some(1) && r[2].align == Some(1), "{r:?}");
    assert!(cadtext::rows("ein langer Text der umbricht", 10.0, 80.0, 1.0).len() > 1, "Umbruch");
    let t: String = cadtext::rows("A%%dB", 1.0, 0.0, 1.0)[0].runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(t, "A°B", "%% in MTEXT");
    // darf an kaputten Codes nicht scheitern
    for s in ["%%", "%", "\\", "\\H", "{{{", "\\U+12", "^", "%%9", "\\S1/2;", "Ž%%"] {
        cadtext::plain(s);
        cadtext::rows(s, 1.0, 5.0, 1.0);
    }
}

#[test]
fn masse() {
    let mut r = Ruler::default();
    assert_eq!((r.len(12345.6), r.len(999.94)), ("12.346 m".into(), "999.9 mm".into()));
    assert_eq!(r.len(1234567.0), "1’234.567 m", "Tausendertrenner");
    r.mm_per_unit = 1000.0;
    assert_eq!((r.len(2.5), r.area(12.345)), ("2.500 m".into(), "12.345 m²".into()));
    r.factor = 2.0;
    assert_eq!((r.len(1.0), r.area(1.0)), ("2.000 m".into(), "4.00 m²".into()), "Kalibrierfaktor quadratisch bei Flächen");
    assert_eq!(parse_length("2,5 m", Unit::Mm), Some(2500.0));
    assert_eq!(parse_length("350cm", Unit::Mm), Some(3500.0));
    assert_eq!(parse_length("90", Unit::Cm), Some(900.0));
    assert_eq!(parse_length("abc", Unit::M), None);
    assert_eq!(parse_length("0", Unit::M), None);
    let m = Measurement { kind: MeasureKind::Area, scale: 0.02, pts: vec![p2(1.1, 2.2), p2(3.0, 4.0), p2(5.5, 0.0)] };
    assert_eq!(Measurement::load(&m.save()), Some(m), "Messung speichern und laden");
    assert_eq!(Measurement::load("Unsinn;x"), None, "kaputte Messung wird verworfen");
    assert!(Measurement::load("Distance;1;1.5,2;3E-05,4").is_some(), "Zahlenformat der Android-App");
}

#[test]
fn beispielplan() {
    let demo = CadFile::read(DEMO.to_vec()).unwrap();
    for (dwg, t) in [(false, "DXF"), (true, "DWG")] {
        let s = round(&demo.doc, dwg).scene(None);
        let ix = Index::new(&s);
        near(s.mm_per_unit, 1.0, 0.0, t);
        // Raumbreite Zimmer: 300 → 5000
        let a = snap::find(&s, &ix, p2(330.0, 340.0), 120.0, []);
        let b = snap::find(&s, &ix, p2(4960.0, 330.0), 120.0, []);
        assert!([a.kind, b.kind].iter().all(|k| matches!(k, SnapType::End | SnapType::Cross)), "Ecken gefangen {t}");
        near(a.p.dist(b.p), 4700.0, 1e-6, "Raumbreite");
        let m = snap::find(&s, &ix, p2(2630.0, 2020.0), 60.0, []);
        assert_eq!(m.kind, SnapType::Center, "Kreiszentrum {t}");
        near(m.p.x, 2600.0, 1e-6, "Zentrum X");
        let table = &s.prims[snap::pick(&s, &ix, p2(2600.0, 2610.0), 60.0).unwrap()];
        assert_eq!(table.kind, Kind::Arc, "Tisch anklicken {t}");
        near(table.pts[1].len(), 600.0, 1e-6, "Tischradius");
        let doors: Vec<_> = s.prims.iter().filter(|p| p.kind == Kind::Arc && !p.full_arc()).collect();
        assert!(doors.len() == 3 && doors.iter().all(|p| layer_name(&s, p) == "Türen"), "Türbögen erben die Ebene des Blocks {t}");
        near(doors.iter().map(|p| p.pts[1].len()).fold(0.0, f64::max), 1000.0, 1e-3, "skalierte Tür");
        for x in ["10000", "Küche / Wohnen"] {
            assert!(s.prims.iter().any(|p| p.text() == x), "{x} {t}");
        }
        let tiles = s.prims.iter().filter(|p| layer_name(&s, p) == "Platten").count();
        assert!((23..=26).contains(&tiles), "Plattenraster {tiles} {t}");
        assert!(s.prims.iter().any(|p| p.dash.is_some() && layer_name(&s, p) == "Achsen"), "Strichpunktlinie {t}");
    }
}

#[test]
fn nur_auf_linie_und_mitte() {
    let s = CadFile::read(DEMO.to_vec()).unwrap().scene(None);
    let ix = Index::new(&s);
    // Aussenkante unten 0..1500: Mitte bei 750
    let m = snap::find(&s, &ix, p2(752.0, -20.0), 60.0, []);
    assert_eq!((m.kind, m.p), (SnapType::Mid, p2(750.0, 0.0)));
    let n = snap::find(&s, &ix, p2(400.0, -20.0), 60.0, []);
    assert_eq!((n.kind, n.p), (SnapType::Near, p2(400.0, 0.0)));
    let f = snap::find(&s, &ix, p2(3700.0, 1200.0), 20.0, []);
    assert_eq!(f.kind, SnapType::None);
    let q = snap::find(&s, &ix, p2(2600.0, 2605.0), 20.0, []);
    assert_eq!(q.kind, SnapType::Quadrant);
    near(q.p.y, 2600.0, 1e-6, "Quadrant");
    // eigene Messpunkte sind auch fangbar
    assert_eq!(snap::find(&s, &ix, p2(3701.0, 1200.0), 20.0, [p2(3700.0, 1200.0)]).kind, SnapType::End);
}

fn block(d: &mut CadDocument, name: &str, base: Vector3) -> Handle {
    let mut b = BlockRecord::new(name);
    b.base_point = base;
    b.handle = d.allocate_handle();
    b.block_entity_handle = d.allocate_handle();
    b.block_end_handle = d.allocate_handle();
    let h = b.handle;
    d.block_records.add(b).unwrap();
    h
}

fn put(d: &mut CadDocument, owner: Option<Handle>, mut e: EntityType) {
    if let Some(h) = owner {
        e.common_mut().owner_handle = h;
    }
    d.add_entity(e).unwrap();
}

fn line(x0: f64, y0: f64, x1: f64, y1: f64) -> EntityType {
    EntityType::Line(Line::from_coords(x0, y0, 0.0, x1, y1, 0.0))
}

#[test]
fn bloecke() {
    let mut d = CadDocument::with_version(DxfVersion::AC1027);
    let b = block(&mut d, "B", v3(10.0, 0.0, 0.0));
    put(&mut d, Some(b), line(10.0, 0.0, 20.0, 0.0));
    let a = block(&mut d, "A", v3(0.0, 0.0, 0.0));
    put(&mut d, Some(a), EntityType::Insert(Insert::new("B", v3(1.0, 0.0, 0.0)).with_rotation(FRAC_PI_2)));
    put(&mut d, None, EntityType::Insert(Insert::new("B", v3(100.0, 50.0, 0.0)).with_uniform_scale(3.0)));
    put(&mut d, None, EntityType::Insert(Insert::new("A", v3(0.0, 0.0, 0.0)).with_uniform_scale(2.0)));
    put(&mut d, None, EntityType::Insert(Insert::new("B", v3(5.0, 5.0, 0.0)).with_normal(v3(0.0, 0.0, -1.0))));
    let mut m = Insert::new("B", v3(0.0, 200.0, 0.0));
    (m.column_count, m.column_spacing, m.row_count, m.row_spacing) = (3, 40.0, 2, 10.0);
    put(&mut d, None, EntityType::Insert(m));
    for dwg in [false, true] {
        let s = round(&d, dwg).scene(None);
        assert_eq!(s.prims.len(), 9, "Anzahl Blockobjekte, dwg {dwg}");
        let x = |i: usize, k: usize| s.prims[i].pts[k];
        near(x(0, 0).x, 100.0, 1e-9, "Basispunkt mit Skalierung");
        near(x(0, 1).x, 130.0, 1e-9, "skaliertes Ende");
        near(x(1, 0).x, 2.0, 1e-9, "verschachtelt X");
        near(x(1, 1).y, 20.0, 1e-9, "verschachtelt Y");
        near(x(2, 0).x, -5.0, 1e-9, "gespiegelt Start");
        near(x(2, 1).x, -15.0, 1e-9, "gespiegelt Ende");
        near(x(8, 0).x, 80.0, 1e-9, "Mehrfacheinfügung X");
        near(x(8, 0).y, 210.0, 1e-9, "Mehrfacheinfügung Y");
    }
}

#[test]
fn block_in_sich_selbst() {
    let mut d = CadDocument::with_version(DxfVersion::AC1027);
    let a = block(&mut d, "A", v3(0.0, 0.0, 0.0));
    put(&mut d, Some(a), line(0.0, 0.0, 1.0, 0.0));
    put(&mut d, Some(a), EntityType::Insert(Insert::new("A", v3(1.0, 0.0, 0.0))));
    put(&mut d, None, EntityType::Insert(Insert::new("A", v3(0.0, 0.0, 0.0))));
    let s = CadFile::from_doc(d).scene(None);
    assert!(s.prims.len() < 100 && s.skipped.contains_key("Block verschachtelt sich selbst"));
}

#[test]
fn ansichtsfenster() {
    let mut d = CadDocument::with_version(DxfVersion::AC1027);
    put(&mut d, None, line(1000.0, 1000.0, 6000.0, 1000.0));
    put(&mut d, None, line(90000.0, 1000.0, 95000.0, 1000.0));
    // Ein neues Dokument bringt das Fenster des Blattes selbst (Nummer 1) schon mit
    if !d.entities().any(|e| matches!(e, EntityType::Viewport(v) if v.id == 1)) {
        let mut sheet = Viewport::new();
        sheet.id = 1;
        d.add_paper_space_entity(EntityType::Viewport(Box::new(sheet))).unwrap();
    }
    let mut vp = Viewport::with_size(v3(100.0, 100.0, 0.0), 160.0, 100.0); // 1:50
    (vp.id, vp.view_height, vp.view_center) = (2, 5000.0, v3(3500.0, 1000.0, 0.0));
    d.add_paper_space_entity(EntityType::Viewport(Box::new(vp))).unwrap();
    d.add_paper_space_entity(line(0.0, 0.0, 297.0, 0.0)).unwrap();
    // Wie in echten Dateien: Das Layout kennt seine Fenster, das erste steht für das Blatt
    let windows: Vec<Handle> = d.entities().filter(|e| matches!(e, EntityType::Viewport(_))).map(|e| e.common().handle).collect();
    for o in d.objects.values_mut() {
        if let acadrust::objects::ObjectType::Layout(l) = o {
            l.plot_paper_units = 1; // Millimeter
            if l.tab_order > 0 {
                l.viewport = windows[0];
                l.viewports.clone_from(&windows);
            }
        }
    }
    for dwg in [false, true] {
        let c = round(&d, dwg);
        assert_eq!(c.layouts.len(), 1);
        let s = c.scene(Some(&c.layouts[0]));
        assert!(s.paper && s.clips.len() == 1, "Ansichtsfenster {:?}, dwg {dwg}", s.clips);
        let l: Vec<_> = s.prims.iter().filter(|p| p.clip >= 0).collect();
        assert_eq!(l.len(), 1, "nur Sichtbares im Fenster");
        near(l[0].pts[0].x, 50.0, 1e-9, "Papierlage");
        near(l[0].pts[1].x, 150.0, 1e-9, "Papierlage Ende");
        near(l[0].pts[0].dist(l[0].pts[1]) / s.scale_at(&l[0].pts), 5000.0, 1e-6, "wahre Länge im Ansichtsfenster");
        let r = Ruler { mm_per_unit: s.mm_per_unit, ..Ruler::default() };
        near(r.mm(4.0 / s.scale_at(&[p2(1.0, 1.0), p2(5.0, 1.0)])), 4.0, 1e-9, "ausserhalb gilt Papier");
    }
}

#[test]
fn bemassung_ohne_block() {
    let mut d = CadDocument::with_version(DxfVersion::AC1027);
    let mut m = DimensionLinear::horizontal(v3(0.0, 0.0, 0.0), v3(500.0, 0.0, 0.0));
    m.set_offset(50.0);
    m.refresh_measurement();
    put(&mut d, None, EntityType::Dimension(Box::new(Dimension::Linear(m))));
    let s = CadFile::from_doc(d).scene(None);
    assert!(s.prims.iter().any(|p| p.kind == Kind::Text && p.text().contains("500")), "Masszahl erzeugt: {:?}", s.skipped);
    assert!(s.prims.iter().filter(|p| p.kind == Kind::Line).count() >= 3, "Masslinien erzeugt");
}

#[test]
fn einheit_schaetzen() {
    let mut d = CadDocument::with_version(DxfVersion::AC1027);
    d.header.insertion_units = 0;
    put(&mut d, None, line(0.0, 0.0, 12.0, 8.0));
    let s = CadFile::from_doc(d).scene(None);
    assert!(s.guessed && s.mm_per_unit == 1000.0, "12 Einheiten sind Meter");
}

/// Kleines PDF von Hand: A4 quer, Plan 1:50, CAD-Ebenen, Bögen als Bézierkurven, gedrehter Text.
fn make_pdf(rotate: i32) -> Vec<u8> {
    let f = |mm: f64| format!("{:.6}", mm * 72.0 / 25.4);
    let cmd = |v: &[f64], op: &str| v.iter().map(|x| f(*x)).collect::<Vec<_>>().join(" ") + " " + op + " ";
    let mut c = String::from("/OC /MC0 BDC 1.417 w 0 0 0 RG ");
    c += &(cmd(&[20.0, 50.0], "m") + &cmd(&[220.0, 50.0], "l S")); // 200 mm = 10 m
    c += &(cmd(&[20.0, 60.0, 94.0, 80.0], "re S") + "EMC "); // 4700 × 4000
    let (x, y, r) = (150.0, 100.0, 12.0);
    let k = 0.5522847498 * r;
    c += "1 0 0 RG 0.5 w ";
    c += &cmd(&[x + r, y], "m");
    c += &cmd(&[x + r, y + k, x + k, y + r, x, y + r], "c");
    c += &cmd(&[x - k, y + r, x - r, y + k, x - r, y], "c");
    c += &cmd(&[x - r, y - k, x - k, y - r, x, y - r], "c");
    c += &cmd(&[x + k, y - r, x + r, y - k, x + r, y], "c h S");
    let (q, k) = (18.0, 0.5522847498 * 18.0); // Türbogen 900 mm
    c += &(cmd(&[200.0 + q, 100.0], "m") + &cmd(&[200.0 + q, 100.0 + k, 200.0 + k, 100.0 + q, 200.0, 100.0 + q], "c S"));
    c += &format!("[8 4] 0 d {}{}[] 0 d ", cmd(&[20.0, 150.0], "m"), cmd(&[120.0, 150.0], "l S"));
    c += &format!("0.5 g {}1 g {}0 g ", cmd(&[20.0, 160.0, 10.0, 5.0], "re f"), cmd(&[40.0, 160.0, 10.0, 5.0], "re f"));
    c += &format!("BT /F1 12 Tf {}(Grundriss EG, Massstab 1:50) Tj ET ", cmd(&[30.0, 20.0], "Td"));
    c += &format!("BT /F1 10 Tf 0 1 -1 0 {}(4000) Tj ET ", cmd(&[15.0, 60.0], "Tm"));
    let o = [
        "<</Type/Catalog/Pages 2 0 R/OCProperties<</OCGs[6 0 R]/D<</Order[6 0 R]>>>>>>".to_string(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        format!(
            "<</Type/Page/Parent 2 0 R/Rotate {rotate}/MediaBox[0 0 {} {}]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>/Properties<</MC0 6 0 R>>>>>>",
            f(297.0),
            f(210.0)
        ),
        format!("<</Length {}>>\nstream\n{c}\nendstream", c.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
        "<</Type/OCG/Name(A-WAND)>>".into(),
    ];
    let mut b = String::from("%PDF-1.6\n");
    let mut at = Vec::new();
    for (i, x) in o.iter().enumerate() {
        at.push(b.len());
        b += &format!("{} 0 obj\n{x}\nendobj\n", i + 1);
    }
    let xr = b.len();
    b += &format!("xref\n0 {}\n0000000000 65535 f \n", o.len() + 1);
    for a in at {
        b += &format!("{a:010} 00000 n \n");
    }
    b += &format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xr}\n%%EOF", o.len() + 1);
    b.into_bytes()
}

#[test]
fn pdf_in_dxf() {
    for rot in [0, 90] {
        let data = Shared::new(make_pdf(rot));
        if let Ok(dir) = std::env::var("LUMEN_TESTDATEIEN") {
            std::fs::write(PathBuf::from(dir).join(format!("testplan{rot}.pdf")), &**data).unwrap();
        }
        assert_eq!(detect(&data), FileKind::Pdf);
        let i = pdf::inspect(&data, 1, "").unwrap();
        assert_eq!(i.sheet(), if rot == 0 { "A4 quer" } else { "A4 hoch" });
        assert_eq!(i.scales.first(), Some(&50), "Massstab erkannt");
        assert!(!i.scan());
        let s = round(&pdf::convert(&data, 1, 50.0, "", &|| false).unwrap(), false).scene(None);
        near(s.mm_per_unit, 1.0, 0.0, "Einheit");
        let ln: Vec<_> = s.prims.iter().filter(|p| p.kind == Kind::Line && p.pts.len() == 2).collect();
        near(ln.iter().map(|p| p.pts[0].dist(p.pts[1])).fold(0.0, f64::max), 10000.0, 0.5, "10 m im Plan");
        assert!(ln.iter().any(|p| layer_name(&s, p) == "A-WAND"), "CAD-Ebene aus dem PDF");
        assert!(ln.iter().any(|p| p.dash.is_some()), "gestrichelt");
        let room = s.prims.iter().find(|p| p.kind == Kind::Line && p.closed && p.pts.len() == 4).expect("Rechteck");
        near(area(&room.pts) / 1e6, 18.8, 0.005, "Raumfläche m²");
        let k = s.prims.iter().find(|p| p.kind == Kind::Arc && p.full_arc()).expect("Kreis erkannt");
        near(k.pts[1].len(), 600.0, 0.5, "Kreisradius");
        let a = s.prims.iter().find(|p| p.kind == Kind::Arc && !p.full_arc()).expect("Bogen erkannt");
        near(a.pts[1].len(), 900.0, 0.8, "Bogenradius");
        near(a.sweep, FRAC_PI_2, 0.002, "Bogenwinkel");
        assert_eq!(s.prims.iter().filter(|p| p.kind == Kind::Fill).count(), 1, "graue Fläche ja, weisse nein");
        assert!(s.prims.iter().any(|p| p.text() == "Grundriss EG, Massstab 1:50"), "Textzeile zusammengefügt");
        let v = s.prims.iter().find(|p| p.text() == "4000").expect("gedrehter Text");
        near(if rot == 0 { v.pts[1].x } else { v.pts[1].y }.abs() / v.pts[1].len(), 0.0, 1e-3, "Textrichtung");
        let (w, h, px) = pdf::render(&data, 1, "", 800).unwrap();
        assert!(w.max(h) == 800 && px.len() == (w * h * 4) as usize && px.iter().any(|b| *b < 100), "Seitenbild");
    }
    assert_eq!(pdf::convert(&Shared::new(make_pdf(0)), 1, 50.0, "", &|| true).err(), Some(PdfError::Cancelled), "Abbruch");
    assert_eq!(pdf::inspect(&Shared::new(b"%PDF-1.4 kaputt".to_vec()), 1, "").err(), Some(PdfError::Broken));
}

#[test]
fn massstab_im_text() {
    let l = |t: &[&str]| t.iter().map(|x| TextLine { text: x.to_string(), size: 10.0, ..TextLine::default() }).collect::<Vec<_>>();
    assert_eq!(find_scales(&l(&["MJERILO 1:100", "1:50", "Neigung 1:12", "Zeit 11:20"])), [100, 50]);
    assert_eq!(find_scales(&l(&["M 1:1’000", "M=1/25"])).len(), 2, "Schreibweisen");
    for (t, n) in [("1:1000", 1000), ("Massstab 1:2500", 2500), ("Massstab:1:50", 50), ("M 1 : 200", 200), ("M1:20", 20)] {
        assert_eq!(find_scales(&l(&[t])), [n], "{t}");
    }
    assert!(find_scales(&l(&["1:50:30", "21:50", "1:50.5"])).is_empty());
}

#[test]
fn verirrtes_objekt_stoert_die_ansicht_nicht() {
    let mut s = Scene::default();
    s.layers.push(LayerInfo { name: "0".into(), color: FG, visible: true, count: 0 });
    let mut add = |a: P2, b: P2| s.add(Prim { pts: [a, b].into_iter().collect(), ..Prim::default() }, None);
    for i in 0..200 {
        add(p2(i as f64, 0.0), p2(i as f64 + 1.0, 100.0));
    }
    add(p2(1e7, 1e7), p2(1e7 + 1.0, 1e7));
    assert!(s.fit().w() < 1000.0);
}

fn samples() -> Option<PathBuf> {
    let d = std::env::var_os("LUMEN_BEISPIELE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../third_party/ACadSharp/samples"));
    if d.join("sample_AC1032.dwg").exists() {
        return Some(d);
    }
    // Auf GitHub müssen die Beispieldateien da sein, sonst wäre der Test wertlos
    assert!(std::env::var_os("CI").is_none(), "Beispieldateien fehlen: {}", d.display());
    eprintln!("Beispieldateien fehlen, Test übersprungen: git submodule update --init");
    None
}

#[test]
fn beispieldateien() {
    let Some(dir) = samples() else { return };
    let mut n = 0;
    for f in std::fs::read_dir(dir).unwrap() {
        let f = f.unwrap().path();
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        if !name.starts_with("sample_AC") {
            continue;
        }
        let c = CadFile::read(std::fs::read(&f).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
        let s = c.scene(None);
        assert!(s.prims.len() > 1800, "{name}: nur {} Elemente", s.prims.len());
        for l in &c.layouts {
            c.scene(Some(l));
        }
        if name.ends_with(".dwg") {
            // „Als DXF speichern“ darf nichts verlieren
            let r = CadFile::read(c.export_dxf().unwrap()).unwrap().scene(None);
            assert_eq!(r.prims.len(), s.prims.len(), "{name} → DXF");
        }
        n += 1;
    }
    assert_eq!(n, 23, "Anzahl Beispieldateien");
}

#[test]
fn farben_ueber_127_in_alter_dwg() {
    let Some(dir) = samples() else { return };
    let s = CadFile::read(std::fs::read(dir.join("sample_AC1009.dwg")).unwrap()).unwrap().scene(None);
    assert!(s.prims.iter().any(|p| p.kind == Kind::Point && p.color == 0xFFFF007F), "Farbe 230");
}

#[test]
fn beschaedigte_dateien() {
    // Abgeschnittene und verfälschte Dateien dürfen einen Fehler melden, aber nicht abstürzen
    let Some(dir) = samples() else { return };
    for name in ["sample_AC1032.dwg", "sample_AC1015.dwg", "sample_AC1009.dwg", "sample_AC1032_binary.dxf"] {
        let data = std::fs::read(dir.join(name)).unwrap();
        for k in 1..8 {
            let mut d = data[..data.len() * k / 8].to_vec();
            let r = std::panic::catch_unwind(|| CadFile::read(d.clone()).map(|c| c.scene(None).prims.len()));
            assert!(r.is_ok(), "{name} abgeschnitten {k}/8");
            d = data.clone();
            for i in (k * 997..d.len()).step_by(7919) {
                d[i] ^= 0x55;
            }
            let r = std::panic::catch_unwind(|| CadFile::read(d).map(|c| c.scene(None).prims.len()));
            assert!(r.is_ok(), "{name} verfälscht {k}");
        }
    }

}

/// Im PDF fehlt bei R V K H D N P C die Angabe, welches Zeichen es ist. Früher wurde aus BORAVAK still „BO A A“.
#[test]
fn pdf_ohne_zeichenangabe() {
    let data = Shared::new(include_bytes!("buchstaben.pdf").to_vec());
    let s = CadFile::from_doc(pdf::convert(&data, 1, 100.0, "", &|| false).unwrap()).scene(None);
    let texts: Vec<_> = s.prims.iter().filter_map(|p| p.text.as_deref()).collect();
    assert_eq!(texts, ["SOBA", "M 1:100"], "vollständig lesbare Wörter bleiben Text");
    let shapes = s.prims.iter().filter(|p| p.kind == Kind::Fill).count();
    assert_eq!(shapes, "BORAVAKHODNIKKUPAONICA".len(), "jeder andere Buchstabe ist als Umriss da");
}
