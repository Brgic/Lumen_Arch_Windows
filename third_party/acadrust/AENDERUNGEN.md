# acadrust 0.7.0, geänderte Kopie

Quelle: <https://github.com/hakanaktt/acadrust> (Lizenz MPL-2.0, siehe `LICENSE`), wie auf crates.io als Version 0.7.0 veröffentlicht.

Geändert:

- `src/io/dwg/r12/entities.rs`: Der Farbindex von Objekten in DWG-Dateien R10 bis R12 wird ohne Vorzeichen gelesen.
  Vorher wurden die Farben 128 bis 255 zu einer anderen Farbe (z. B. 230 zu 26).

Weggelassen, weil hier nicht gebraucht: Tests, Beispiele, Dokumentation, Testdaten und die Module für Civil 3D und Architecture
(`src/classes/aec/civil`, `src/classes/aec/arch`). Die gleichnamigen Cargo-Features lassen sich in dieser Kopie deshalb nicht einschalten.
