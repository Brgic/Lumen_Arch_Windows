<p align="center"><img src="assets/logo.png" width="96" alt="Logo von Lumen Arch"></p>
<h1 align="center">Lumen Arch für Windows</h1>
<p align="center">Pläne öffnen und messen: DWG, DXF und PDF. Schnell, offline, ohne Installation.</p>
<p align="center"><a href="https://github.com/Brgic/Lumen_Arch_Windows/releases/latest"><b>LumenArch.exe herunterladen</b></a></p>

![Grundriss mit gemessener Distanz, Fläche, Winkel und Kette](docs/bilder/messungen.png)

Windows-Schwester der Android-App [Lumen Arch](https://github.com/Brgic/Lumen_Arch), in reinem Rust, gezeichnet über die Grafikkarte.

## Starten

1. [`LumenArch.exe`](https://github.com/Brgic/Lumen_Arch_Windows/releases/latest) herunterladen (Windows 10 oder 11, 64 Bit) und öffnen. Eine Installation gibt es nicht.
2. Die Datei ist nicht signiert. Fragt Windows nach, auf „Weitere Informationen“ und dann „Trotzdem ausführen“ klicken.
3. Einen Plan ins Fenster ziehen oder mit dem Beispielplan ausprobieren.

## Was es kann

- **DWG und DXF lesen**, von R12 bis AutoCAD 2018 und neuer, samt Blöcken, Bemassungen, Schraffuren, Texten, Tabellen, Führungslinien und Layouts mit Ansichtsfenstern
- **PDF in DXF umwandeln** und sofort öffnen: Linien, Kreise und Bögen werden zu echten CAD-Objekten, Texte bleiben Texte (ausser das PDF nennt die Buchstaben nicht, dann werden sie als Umriss gezeichnet), CAD-Ebenen im PDF werden übernommen. Der Massstab wird im Plan gesucht („M 1:50“) und vorgeschlagen.
- **Gescannte PDFs** als Bild hinterlegen
- **Messen**: Distanz, Kette, Fläche mit Umfang, Winkel; ein Klick auf ein Objekt zeigt Länge, Radius, Fläche und Ebene
- **Punktfang** auf Ecken, Mitten, Zentren, Quadranten und Schnittpunkte; auf Wunsch nur waagrecht/senkrecht
- **Kalibrieren** an einer bekannten Strecke, falls der Massstab nicht stimmt
- Mehrere Pläne in Reitern, Ebenen ein- und ausblenden, heller oder dunkler Hintergrund
- Messungen bleiben beim Plan gespeichert und lassen sich als Text kopieren
- Als DXF speichern

## Bilder

| | |
|---|---|
| ![Kreis angeklickt, unten Radius, Umfang und Fläche](docs/bilder/objekt.png) | ![Liste der Ebenen, die Möbel sind ausgeblendet](docs/bilder/ebenen.png) |
| **Objekt anklicken:** Radius, Umfang, Fläche und Ebene | **Ebenen** ein- und ausblenden |
| ![Fenster zum Umwandeln mit Vorschau und Massstab 1:50](docs/bilder/pdf-umwandeln.png) | ![Der umgewandelte Plan](docs/bilder/pdf-als-dxf.png) |
| **PDF öffnen:** Der Massstab wird im Plan gefunden | **Als DXF:** Linien, Bögen und Texte sind echte Objekte |
| ![Derselbe Plan auf weissem Grund](docs/bilder/hell.png) | ![Türe und Tisch stark vergrössert](docs/bilder/zoom.png) |
| **Heller Hintergrund** auf Wunsch | **Scharf** bei jedem Zoom |

## Tempo

| Plan | Gerät | Ergebnis |
|---|---|---|
| Elektroplan aus PDF, 26'000 Elemente | Laptop, Intel Iris Plus | ganzer Plan 77, 5-fach gezoomt 175 Bilder/s |
| DXF mit 300'000 Linien, 19 MB | GitHub-Rechner | in rund 1.1 s gelesen und aufgebaut |

Den eigenen Plan misst das Programm unter Menü → „Über diese Datei“ → „Tempo messen“.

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

Ein Tag wie `v1.0` baut, prüft und veröffentlicht ein Release; der Text dazu steht in `docs/release-v1.0.md`.

## Lizenz

Der eigene Code steht unter der [MIT-Lizenz](LICENSE). Davon ausgenommen sind:

- `third_party/acadrust`: [MPL-2.0](third_party/acadrust/LICENSE), mit den Änderungen in [AENDERUNGEN.md](third_party/acadrust/AENDERUNGEN.md)
- Schrift Roboto Flex: [SIL Open Font License](crates/gpu/src/RobotoFlex-OFL.txt)
- Alle weiteren Bibliotheken: siehe [LIZENZEN.txt](LIZENZEN.txt)
