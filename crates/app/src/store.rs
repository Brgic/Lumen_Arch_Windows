//! Was sich das Programm merkt: zuletzt geöffnete Pläne, Messungen, Kalibrierung. Alles lokal im Benutzerordner.

use lumen_arch_core::cadfile::write_safe;
use lumen_arch_core::geom::Box2;
use lumen_arch_core::measure::{Measurement, Unit};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SHOW: usize = 30;
const KEEP: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub title: String,
    /// Sekunden seit 1970.
    pub when: u64,
    /// Originaldatei; leer bei umgewandelten PDFs, die liegen im Programmordner.
    pub source: PathBuf,
    /// Prüfsumme des Inhalts beim letzten Öffnen.
    pub hash: String,
}

/// Was man sich zu einem Plan merkt.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub factor: f64,
    pub mm_per_unit: f64,
    pub unit: Unit,
    pub light: bool,
    pub weights: bool,
    /// Messungen mit dem Namen des Planblatts (leer = Modell).
    pub marks: Vec<(String, Measurement)>,
}

impl Default for State {
    fn default() -> Self {
        State { factor: 1.0, mm_per_unit: 0.0, unit: Unit::Auto, light: false, weights: true, marks: Vec::new() }
    }
}

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
}

pub fn hash(data: &[u8]) -> String {
    Sha256::digest(data).iter().take(10).map(|b| format!("{b:02x}")).collect()
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

impl Store {
    /// %APPDATA%\Lumen Arch; mit LUMEN_ARCH_DATEN lässt sich ein anderer Ordner wählen (z. B. auf einem USB-Stick).
    pub fn open() -> Store {
        let dir = std::env::var_os("LUMEN_ARCH_DATEN").map(PathBuf::from).unwrap_or_else(|| {
            let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".local/share")));
            base.unwrap_or_else(std::env::temp_dir).join("Lumen Arch")
        });
        Store::at(dir)
    }

    pub fn at(dir: PathBuf) -> Store {
        let _ = std::fs::create_dir_all(dir.join("plans"));
        Store { dir }
    }

    fn file(&self, id: &str, ext: &str) -> PathBuf {
        self.dir.join("plans").join(format!("{id}{ext}"))
    }

    /// Zeichnung eines umgewandelten PDFs.
    pub fn cad(&self, id: &str) -> PathBuf {
        self.file(id, ".dxf")
    }

    fn all(&self) -> Vec<Entry> {
        let text = std::fs::read_to_string(self.dir.join("index.txt")).unwrap_or_default();
        text.lines()
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                let [id, kind, title, when, source, hash] = f[..] else { return None };
                Some(Entry {
                    id: id.into(),
                    kind: kind.into(),
                    title: title.into(),
                    when: when.parse().ok()?,
                    source: source.into(),
                    hash: hash.into(),
                })
            })
            .collect()
    }

    pub fn list(&self) -> Vec<Entry> {
        let mut l = self.all();
        l.truncate(SHOW);
        l
    }

    pub fn find(&self, id: &str) -> Option<Entry> {
        self.all().into_iter().find(|e| e.id == id)
    }

    fn write(&self, l: &[Entry]) {
        let line = |e: &Entry| {
            let source = e.source.to_string_lossy();
            format!("{}\t{}\t{}\t{}\t{source}\t{}", e.id, clean(&e.kind), clean(&e.title), e.when, e.hash)
        };
        let text: Vec<String> = l.iter().map(line).collect();
        let _ = write_safe(&self.dir.join("index.txt"), text.join("\n").as_bytes());
    }

    /// Setzt den Plan an den Anfang der Liste.
    pub fn touch(&self, mut e: Entry) {
        e.when = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut l = self.all();
        l.retain(|x| x.id != e.id);
        l.insert(0, e);
        for old in l.drain(KEEP.min(l.len())..) {
            // Messungen zu eigenen Dateien bleiben erhalten, nur Kopien umgewandelter PDFs werden aufgeräumt
            if old.source.as_os_str().is_empty() {
                self.erase(&old.id);
            }
        }
        self.write(&l);
    }

    /// Entfernt den Plan aus der Liste samt Messungen. Die Originaldatei wird nie angefasst.
    pub fn remove(&self, id: &str) {
        let mut l = self.all();
        l.retain(|e| e.id != id);
        self.write(&l);
        self.erase(id);
    }

    fn erase(&self, id: &str) {
        for ext in [".dxf", ".txt", ".png", ".box"] {
            let _ = std::fs::remove_file(self.file(id, ext));
        }
    }

    /// Kennung einer Datei auf der Platte. Eine verschobene oder kopierte Datei bekommt die Messungen des gleichen Inhalts mit.
    pub fn adopt(&self, path: &Path, content: &str) -> (String, bool) {
        let full = std::path::absolute(path).unwrap_or_else(|_| path.into());
        let id = hash(full.to_string_lossy().to_lowercase().as_bytes());
        let l = self.all();
        if let Some(e) = l.iter().find(|e| e.id == id) {
            return (id, e.hash != content);
        }
        // Ohne bekannten Inhalt gibt es nichts zu vergleichen, sonst erbt jeder Plan fremde Messungen
        if !content.is_empty()
            && !self.file(&id, ".txt").exists()
            && let Some(e) = l.iter().find(|e| e.hash == content && self.file(&e.id, ".txt").exists())
        {
            let _ = std::fs::copy(self.file(&e.id, ".txt"), self.file(&id, ".txt"));
        }
        (id, false)
    }

    pub fn load(&self, id: &str) -> State {
        let mut s = State::default();
        let text = std::fs::read_to_string(self.file(id, ".txt")).unwrap_or_default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            let num = || v.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite());
            match k {
                "factor" => s.factor = num().unwrap_or(1.0),
                "mm" => s.mm_per_unit = num().unwrap_or(0.0),
                "unit" => {
                    s.unit = match v {
                        "Mm" => Unit::Mm,
                        "Cm" => Unit::Cm,
                        "M" => Unit::M,
                        _ => Unit::Auto,
                    }
                }
                "light" => s.light = v == "1",
                "weights" => s.weights = v == "1",
                "m" => {
                    if let Some((space, m)) = v.split_once('\t')
                        && let Some(m) = Measurement::load(m)
                    {
                        s.marks.push((space.into(), m));
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// Gleiches Textformat wie in der Android-App.
    pub fn save(&self, id: &str, s: &State) -> std::io::Result<()> {
        let mut t = format!(
            "factor={}\nmm={}\nunit={:?}\nlight={}\nweights={}",
            s.factor, s.mm_per_unit, s.unit, s.light as u8, s.weights as u8
        );
        for (space, m) in &s.marks {
            t += &format!("\nm={}\t{}", clean(space), m.save());
        }
        write_safe(&self.file(id, ".txt"), t.as_bytes())
    }

    /// Legt ein Seitenbild samt Lage ab oder entfernt das alte.
    pub fn save_picture(&self, id: &str, p: Option<(&lumen_arch_gpu::Picture, Box2)>) -> Result<(), String> {
        let (png, lage) = (self.file(id, ".png"), self.file(id, ".box"));
        let Some((p, b)) = p else {
            let _ = std::fs::remove_file(png);
            let _ = std::fs::remove_file(lage);
            return Ok(());
        };
        let mut data = Vec::new();
        let mut e = png::Encoder::new(&mut data, p.w, p.h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().and_then(|mut w| w.write_image_data(&p.rgba)).map_err(|e| e.to_string())?;
        write_safe(&png, &data).map_err(|e| e.to_string())?;
        write_safe(&lage, format!("{};{};{};{}", b.x0, b.y0, b.x1, b.y1).as_bytes()).map_err(|e| e.to_string())
    }

    pub fn picture(&self, id: &str) -> Option<(lumen_arch_gpu::Picture, Box2)> {
        let b = std::fs::read_to_string(self.file(id, ".box")).ok()?;
        let b: Vec<f64> = b.split(';').filter_map(|v| v.trim().parse().ok()).collect();
        let [x0, y0, x1, y1] = b[..] else { return None };
        let file = std::io::BufReader::new(std::fs::File::open(self.file(id, ".png")).ok()?);
        let mut r = png::Decoder::new(file).read_info().ok()?;
        let mut rgba = vec![0; r.output_buffer_size()?];
        let i = r.next_frame(&mut rgba).ok()?;
        (i.color_type == png::ColorType::Rgba).then_some((lumen_arch_gpu::Picture { w: i.width, h: i.height, rgba }, Box2::new(x0, y0, x1, y1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_arch_core::geom::p2;
    use lumen_arch_core::measure::MeasureKind;

    fn store(n: &str) -> Store {
        let d = std::env::temp_dir().join(format!("lumen-arch-test-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Store::at(d)
    }
    fn entry(id: &str, source: &str, hash: &str) -> Entry {
        Entry { id: id.into(), kind: "DWG".into(), title: "Plan\tA".into(), when: 0, source: source.into(), hash: hash.into() }
    }

    #[test]
    fn messungen_bleiben_beim_plan() {
        let s = store("marks");
        let m = Measurement { kind: MeasureKind::Distance, pts: vec![p2(1.0, 2.0), p2(2600000.125, 4.0)], scale: 0.02 };
        let st = State { factor: 1.25, mm_per_unit: 10.0, unit: Unit::Cm, light: true, weights: false, marks: vec![("Layout 1".into(), m)] };
        s.save("x", &st).unwrap();
        assert_eq!(s.load("x"), st);
        assert_eq!(s.load("fehlt"), State::default());
    }

    #[test]
    fn liste_und_verschobene_datei() {
        let s = store("list");
        let (a, changed) = s.adopt(Path::new("/tmp/a.dwg"), "h1");
        assert!(!changed);
        s.touch(entry(&a, "/tmp/a.dwg", "h1"));
        s.save(&a, &State { factor: 2.0, ..State::default() }).unwrap();
        assert_eq!(s.list()[0].title, "Plan A", "Tabulator stört die Liste nicht");
        assert!(s.adopt(Path::new("/tmp/a.dwg"), "h2").1, "geänderter Inhalt wird bemerkt");
        let (b, _) = s.adopt(Path::new("/tmp/ordner/b.dwg"), "h1");
        assert!(b != a && s.load(&b).factor == 2.0, "Kopie bringt die Messungen mit");
        for i in 0..150 {
            s.touch(entry(&format!("n{i}"), "/tmp/n", "x"));
        }
        assert_eq!(s.list().len(), SHOW);
        assert_eq!(s.load(&a).factor, 2.0, "Messungen überleben, auch wenn der Plan aus der Liste fällt");
        s.remove("n149");
        assert_eq!(s.list()[0].id, "n148");
    }

    #[test]
    fn fremde_messungen_bleiben_draussen() {
        let s = store("fremd");
        s.touch(entry("beispielplan", "", ""));
        s.save("beispielplan", &State { factor: 2.0, ..State::default() }).unwrap();
        let (id, _) = s.adopt(Path::new("/tmp/neu.dxf"), "");
        assert_eq!(s.load(&id), State::default());
    }

    #[test]
    fn seitenbild() {
        let s = store("bild");
        let p = lumen_arch_gpu::Picture { w: 2, h: 1, rgba: vec![1, 2, 3, 255, 4, 5, 6, 255] };
        s.save_picture("a", Some((&p, Box2::new(0.0, 0.0, 200.0, 100.5)))).unwrap();
        let (q, b) = s.picture("a").unwrap();
        assert_eq!((q.w, q.rgba, b.y1), (2, p.rgba, 100.5));
        s.save_picture("a", None).unwrap();
        assert!(s.picture("a").is_none());
    }
}
