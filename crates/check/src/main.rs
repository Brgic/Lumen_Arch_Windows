//! check dump <datei> <ausgabe>    → aufgelöste Zeichnung als Text, zum Vergleich mit dem C#-Kern

use lumen_arch_core::cadfile::CadFile;
use lumen_arch_core::scene::Scene;
use lumen_arch_core::scene::Camera;
use lumen_arch_gpu::{Look, Painter, compile, wgpu};
use std::fmt::Write;
use std::time::Instant;

fn f(v: f64) -> String {
    let v = (v * 1000.0).round() / 1000.0;
    format!("{}", if v == 0.0 { 0.0 } else { v })
}

fn scene(o: &mut String, key: &str, s: &Scene) {
    let e = &s.extents;
    let _ = writeln!(
        o,
        "scene {key} prims {} ext {} {} {} {} mm {} guess {} clips {}",
        s.prims.len(), f(e.x0), f(e.y0), f(e.x1), f(e.y1), s.mm_per_unit, s.guessed as u8, s.clips.len()
    );
    for (k, n) in &s.skipped {
        let _ = writeln!(o, "skip {k} x{n}");
    }
    for p in &s.prims {
        let l = &s.layers[p.layer as usize];
        let pts: Vec<String> = p.pts.iter().take(400).map(|q| format!("{},{}", f(q.x), f(q.y))).collect();
        let _ = writeln!(
            o,
            "p {}|{:?}|{}|{}|{:X}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            p.name, p.kind, l.name, l.visible as u8, p.color, f(p.weight as f64), f(p.width as f64), p.dash.is_some() as u8, p.closed as u8,
            p.clip, f(p.a0), f(p.sweep), p.text(), pts.join(" ")
        );
    }
}

fn painter() -> Painter {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .expect("keine Grafikschnittstelle gefunden");
    let i = adapter.get_info();
    println!("Grafik: {} ({:?}, {:?})", i.name, i.backend, i.device_type);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .unwrap();
    Painter::new(&adapter, &device, &queue)
}

fn save_png(path: &str, (w, h): (u32, u32), rgba: &[u8]) {
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(rgba).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a != "dump") {
        lumen_arch_gpu::font::install(); // der Vergleich mit dem C#-Kern braucht dessen grobe Textmessung
    }
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["dump", path, out] => {
            let t = Instant::now();
            let c = match std::fs::read(path).map_err(|e| e.to_string()).and_then(CadFile::read) {
                Ok(c) => c,
                Err(e) => {
                    println!("{path}: FEHLER {e}");
                    std::process::exit(1);
                }
            };
            let ms = t.elapsed().as_millis();
            let mut o = String::new();
            let d = &c.doc;
            let _ = writeln!(o, "version {}\nlayers {}\nlinetypes {}\nblocks {}\nlayouts {}\nunits {}", c.version, d.layers.len(), d.line_types.len(), d.block_records.len(), c.layouts.join("|"), d.header.insertion_units);
            scene(&mut o, "Modell", &c.scene(None));
            for l in &c.layouts {
                scene(&mut o, l, &c.scene(Some(l)));
            }
            std::fs::write(out, o).unwrap();
            println!("{path} {ms} ms, Hinweise {}", c.warnings);
        }
        // Gittertest: so viele Linien, dazu alle 100 Linien ein Kreis und ein Text
        ["gross", n, out] => std::fs::write(out, big(n.parse().unwrap())).unwrap(),
        ["zeit", path] => {
            for _ in 0..3 {
                let t = Instant::now();
                let data = std::fs::read(path).unwrap();
                let mb = data.len() as f64 / 1e6;
                let a = t.elapsed();
                let c = CadFile::read(data).unwrap();
                let b = t.elapsed();
                let s = c.scene(None);
                let d = t.elapsed();
                let ix = lumen_arch_core::snap::Index::new(&s);
                let e = t.elapsed();
                let mid = s.extents.center();
                let r = s.extents.size() / 200.0;
                let t2 = Instant::now();
                for i in 0..200 {
                    std::hint::black_box(lumen_arch_core::snap::find(&s, &ix, mid + lumen_arch_core::geom::p2(i as f64, 0.0), r, []));
                }
                println!(
                    "{mb:.1} MB, {} Elemente: laden {:.0} ms, lesen {:.0} ms, aufbauen {:.0} ms, Verzeichnis {:.0} ms, Fang {:.3} ms",
                    s.prims.len(), a.as_secs_f64() * 1e3, (b - a).as_secs_f64() * 1e3, (d - b).as_secs_f64() * 1e3, (e - d).as_secs_f64() * 1e3,
                    t2.elapsed().as_secs_f64() * 1e3 / 200.0
                );
            }
        }
        ["dxf", path, out] => {
            let c = CadFile::read(std::fs::read(path).unwrap()).unwrap();
            std::fs::write(out, c.export_dxf().unwrap()).unwrap();
        }
        ["pdf", path, out, page, scale] => {
            use lumen_arch_core::pdf;
            let data = std::sync::Arc::new(std::fs::read(path).unwrap());
            let t = Instant::now();
            let i = pdf::inspect(&data, page.parse().unwrap(), "").unwrap();
            let a = t.elapsed();
            let d = pdf::convert(&data, page.parse().unwrap(), scale.parse().unwrap(), "", &|| false).unwrap();
            let b = t.elapsed();
            std::fs::write(out, CadFile::from_doc(d).export_dxf().unwrap()).unwrap();
            println!("{} {i:?} prüfen {a:?}, umwandeln {:?}", i.sheet(), b - a);
        }
        // Zeichnet ohne Fenster: Zoom 1 = ganzer Plan, cx/cy in Zeichnungseinheiten
        ["bild", path, out, ref rest @ ..] => {
            let n = |i: usize, d: f64| rest.get(i).and_then(|x| x.parse().ok()).unwrap_or(d);
            let c = CadFile::read(std::fs::read(path).unwrap()).unwrap();
            let layout = rest.get(6).copied().filter(|l| !l.is_empty());
            let s = c.scene(layout);
            let p = painter();
            let mut v = Camera::fit(&s.extents, n(0, 1600.0), n(1, 1000.0), 20.0);
            v.k *= n(2, 1.0);
            (v.x, v.y) = (n(3, v.x), n(4, v.y));
            let look = Look { dark: rest.get(5) != Some(&"hell"), weights: true, dp: 1.0 };
            let mut g = p.upload(&s, compile(&s), None);
            let t = p.target(v.w as u32, v.h as u32);
            p.draw(&mut g, &s, &v, &look, &t);
            save_png(out, t.size, &p.read(&t));
        }
        // Bilder pro Sekunde beim Verschieben und Zoomen
        ["tempo", path, ref rest @ ..] => {
            let n = |i: usize, d: f64| rest.get(i).and_then(|x| x.parse().ok()).unwrap_or(d);
            let (w, h) = (n(0, 1920.0), n(1, 1080.0));
            let t0 = Instant::now();
            let s = CadFile::read(std::fs::read(path).unwrap()).unwrap().scene(None);
            let t1 = Instant::now();
            let c = compile(&s);
            let t2 = Instant::now();
            println!("{} Elemente, {} Dreiecke und Striche, {} Buchstaben", s.prims.len(), c.inst.len(), c.glyphs.len());
            let p = painter();
            let t3 = Instant::now();
            let mut g = p.upload(&s, c, None);
            let t = p.target(w as u32, h as u32);
            let look = Look { dark: true, weights: true, dp: 1.0 };
            let fit = Camera::fit(&s.extents, w, h, 20.0);
            p.draw(&mut g, &s, &fit, &look, &t);
            p.wait();
            println!(
                "lesen und aufbauen {:.0} ms, aufbereiten {:.0} ms, hochladen und erstes Bild {:.0} ms",
                (t1 - t0).as_secs_f64() * 1e3, (t2 - t1).as_secs_f64() * 1e3, t3.elapsed().as_secs_f64() * 1e3
            );
            for (name, zoom) in [("ganzer Plan", 1.0), ("4-fach", 4.0), ("20-fach", 20.0)] {
                let start = Instant::now();
                let mut frames = 0;
                while start.elapsed().as_secs_f64() < 3.0 {
                    let mut v = fit;
                    v.k *= zoom;
                    v.x += (frames as f64 * 0.05).sin() * s.extents.w() * 0.2;
                    p.draw(&mut g, &s, &v, &look, &t);
                    p.wait();
                    frames += 1;
                }
                let fps = frames as f64 / start.elapsed().as_secs_f64();
                println!("{name}: {fps:.0} Bilder pro Sekunde ({:.1} ms) bei {w} × {h}", 1000.0 / fps);
            }
        }
        _ => println!("check dump <datei> <ausgabe>"),
    }
}

/// DXF mit n Linien in Reihen von 1000, dazwischen Kreise und Texte.
fn big(n: usize) -> String {
    let mut o = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for i in 0..n {
        let (x, y) = ((i % 1000) as f64 * 100.0, (i / 1000) as f64 * 100.0);
        let (dx, dy) = [(80.0, 0.0), (0.0, 80.0), (60.0, 60.0), (80.0, 30.0)][i % 4];
        let _ = write!(o, "0\nLINE\n8\nE{}\n62\n{}\n10\n{x}\n20\n{y}\n30\n0\n11\n{}\n21\n{}\n31\n0\n", i % 20, i % 7 + 1, x + dx, y + dy);
        if i % 100 == 0 {
            let _ = write!(o, "0\nCIRCLE\n8\nKreise\n10\n{x}\n20\n{y}\n30\n0\n40\n35\n0\nTEXT\n8\nTexte\n10\n{x}\n20\n{y}\n30\n0\n40\n25\n1\nR{i}\n");
        }
    }
    o + "0\nENDSEC\n0\nEOF\n"
}
