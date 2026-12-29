# Lumen Arch für Windows

Programm zum Öffnen und Messen von Plänen: **DWG**, **DXF** und **PDF**. Windows-Schwester der Android-App [Lumen Arch](https://github.com/Brgic/Lumen_Arch), in reinem Rust, gezeichnet über die Grafikkarte.

Eine einzelne Datei, `LumenArch.exe`, ohne Installation. Ab Windows 10 (64 Bit).

## Was es kann

- **DWG und DXF lesen**, von R12 bis AutoCAD 2018 und neuer, samt Blöcken, Bemassungen, Schraffuren, Texten, Tabellen, Führungslinien und Layouts mit Ansichtsfenstern
- **PDF in DXF umwandeln** und sofort öffnen: Linien, Kreise und Bögen werden zu echten CAD-Objekten, Texte bleiben Texte, CAD-Ebenen im PDF werden übernommen. Der Massstab wird im Plan gesucht („M 1:50“) und vorgeschlagen.
- **Gescannte PDFs** als Bild hinterlegen
- **Messen**: Distanz, Kette, Fläche mit Umfang, Winkel; ein Klick auf ein Objekt zeigt Länge, Radius, Fläche und Ebene
- **Punktfang** auf Ecken, Mitten, Zentren, Quadranten und Schnittpunkte; auf Wunsch nur waagrecht/senkrecht
- **Kalibrieren** an einer bekannten Strecke, falls der Massstab nicht stimmt
- Mehrere Pläne in Reitern, Ebenen ein- und ausblenden, heller oder dunkler Hintergrund
- Messungen bleiben beim Plan gespeichert und lassen sich als Text kopieren
- Als DXF speichern

## Bedienung

| | |
|---|---|
| Mausrad | zoomen, der Punkt unter dem Zeiger bleibt stehen |
| Mittlere Taste | verschieben; Doppelklick zeigt den ganzen Plan |
| Linke Taste | Punkt setzen; mit Ziehen verschieben |
| Rechte Taste oder Enter | Kette oder Fläche fertig |
| Esc | abbrechen |
| V D K F W O | Ansicht, Distanz, Kette, Fläche, Winkel, Objekt |
| P oder F3 | Punktfang |
| R oder F8 | nur waagrecht/senkrecht (kurz: Umschalt halten) |
| F1 | alle Tastenkürzel |

## Grenzen

- Gescannte PDFs enthalten keine Linien: messen geht, Punkte fangen nicht.
- 3D-Körper (ACIS), eingebettete Bilder und externe Referenzen werden nicht gezeichnet. Was fehlt, steht unter „Über diese Datei“.
- Schriften werden durch Roboto Flex ersetzt.
- Fehlt in der Datei die Einheit, wird sie aus der Plangrösse geschätzt und orange angezeigt.
- Die `.exe` ist nicht signiert. Windows fragt beim ersten Start nach („Weitere Informationen“, dann „Trotzdem ausführen“).

## Privatsphäre

Das Programm geht nie ins Internet und enthält keinen Code dafür. Bei jedem Push wird geprüft, dass das so bleibt: Die `.exe` darf keine Netzwerk-Bibliothek von Windows einbinden. Messungen und umgewandelte PDFs liegen in `%APPDATA%\Lumen Arch`; es bleiben die letzten 30 Pläne. Originaldateien werden nie verändert.

## Technik

- `crates/core`: Lesen, Umwandeln, Zeichenliste, Fang und Messen, ohne Oberfläche und einzeln testbar
- `crates/gpu`: Zeichnen mit [wgpu](https://github.com/gfx-rs/wgpu)
- `crates/app`: Oberfläche mit [egui](https://github.com/emilk/egui)
- `crates/check`: Werkzeug zum Vergleichen, Zeichnen ohne Fenster und Tempo messen
- `third_party/acadrust`: [acadrust](https://crates.io/crates/acadrust) 0.7.0 (MPL-2.0) mit einer Korrektur, siehe `AENDERUNGEN.md` dort
- `third_party/ACadSharp`: Submodul, nur für die Beispieldateien der Tests
- PDF lesen und darstellen: [hayro](https://github.com/LaurenzV/hayro)
- `tests/windows`: bedient das fertige Programm auf Windows, Bilder im Zweig `pruefbilder`

```
git clone --recursive https://github.com/Brgic/Lumen_Arch_Windows
cargo test --release -p lumen-arch-core
cargo build --release -p lumen-arch                       # target/release/LumenArch.exe
cargo run --release -p check -- tempo plan.dxf  # Bilder pro Sekunde
```

Lizenzen der verwendeten Bibliotheken: `LIZENZEN.txt`. Schrift: Roboto Flex (SIL Open Font License).
