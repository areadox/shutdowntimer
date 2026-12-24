# Auto-Shutdown

🇩🇪 Deutsch · [🇬🇧 English](README.en.md)

Kleines Windows-Tool in Rust, das im Infobereich (Tray) läuft:
Zur eingestellten Uhrzeit erscheint ein Countdown-Fenster. Wird es nicht rechtzeitig mit
**„PC anlassen“** bestätigt, fährt der PC herunter.

## Download

Die fertige `auto-shutdown.exe` gibt es unter
[**Releases**](https://github.com/areadox/shutdowntimer/releases/latest).
Herunterladen, an einen beliebigen Ort legen und starten – keine Installation nötig.

> Die .exe ist nicht signiert. Windows SmartScreen kann beim ersten Start warnen –
> „Weitere Informationen“ → „Trotzdem ausführen“.

## Funktionen

- **Tray-Symbol** mit Tooltip („Nächste Abfrage: heute 23:00“)
- **Linksklick** öffnet die Einstellungen, **Rechtsklick** das Menü:
  - Abfrage aktiv (an/aus)
  - Wiederholungen für heute beenden (nur sichtbar, wenn eine Wiederholung ansteht)
  - Nächste Abfrage aussetzen
  - Abfrage testen (15-Sekunden-Countdown, fährt nicht herunter)
  - Einstellungen …
  - Beenden
- **Einstellungsfenster**
  - Uhrzeit der Abfrage
  - Vorwarnzeit in Sekunden (10–3600)
  - Erneut fragen nach X Minuten, wenn „PC anlassen“ gewählt wurde (0 = erst am nächsten Tag)
  - Abfrage aktiv
  - Programme zwangsweise beenden (`shutdown /f` – ungespeicherte Daten gehen verloren)
  - Mit Windows starten (Eintrag unter `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`)
  - Sprache: automatisch (nach Windows), Deutsch oder English
- **Countdown-Fenster** immer im Vordergrund, mit Restzeit und Fortschrittsbalken
  (in den letzten 10 Sekunden rot). Buttons:
  - **Anlassen (X Min.)** – PC bleibt an, nach X Minuten wird erneut gefragt
  - **Heute nicht mehr fragen** – PC bleibt an, die Wiederholungen werden abgebrochen;
    erst zur nächsten regulären Uhrzeit wird wieder gefragt
  - **Jetzt herunterfahren**

  Steht „Danach erneut fragen“ auf 0, gibt es nur „PC anlassen“ und „Jetzt herunterfahren“.
- War der PC zum geplanten Zeitpunkt im Standby, wird die Abfrage nicht nachgeholt
  (Kulanz 5 Minuten), sondern auf den nächsten Termin verschoben
- Nur eine Instanz: ein zweiter Start öffnet die Einstellungen der laufenden Instanz
- Eingebettetes Programmsymbol, moderne Windows-Steuerelemente, DPI-Unterstützung

Einstellungen werden in `%APPDATA%\AutoShutdown\einstellungen.ini` gespeichert.

## Bauen

Voraussetzung: Rust mit MSVC-Toolchain (Visual Studio Build Tools inkl. Windows SDK).

```powershell
cargo build --release
```

Die fertige Datei liegt unter `target\release\auto-shutdown.exe` und kann an einen
beliebigen Ort kopiert werden (keine Installation nötig).

### Neues Release veröffentlichen

Die Version wird mit jedem Release um eins erhöht (0.2.1, 0.2.2, …):

1. Version in `Cargo.toml` und `res/app.rc` erhöhen, `Cargo.lock` aktualisieren
   (`cargo check` genügt).
2. Committen und auf `main` pushen.

Ändert ein Push die Version in der `Cargo.toml`, baut GitHub Actions automatisch die .exe,
legt den Tag `v<Version>` an und erstellt das Release (`.github/workflows/release.yml`).
Pushes ohne neue Version lösen kein Release aus. Manuell geht es auch über
**Actions → Release → Run workflow**.

## Projektaufbau

```
shutdowntimer/
├─ .github/workflows/release.yml   baut die .exe und erstellt das Release
├─ Cargo.toml
├─ build.rs            bettet die Ressourcen in die .exe ein
├─ res/
│  ├─ app.rc           Ressourcen-Skript (Symbol, Manifest, Dateiinfos)
│  ├─ app.manifest     moderne Steuerelemente + DPI
│  └─ icon.ico         Programmsymbol
├─ src/main.rs         Programm (reine Win32-API über windows-sys)
└─ src/sprache.rs      Texte Deutsch/Englisch
```

## Hinweise

- Ein bereits ausgelöstes Herunterfahren lässt sich (solange noch möglich) mit `shutdown /a` abbrechen.
- In Spielen im exklusiven Vollbildmodus kann das Countdown-Fenster verdeckt sein – im
  randlosen Fenstermodus erscheint es zuverlässig im Vordergrund.

## Unterstützen

Wenn Ihnen das Programm hilft, freue ich mich über einen Kaffee: [ko-fi.com/areadox](https://ko-fi.com/areadox) – freiwillig und ohne Gegenleistung.

## Lizenz

Copyright (C) 2026 areadox

Auto-Shutdown ist freie Software: Sie dürfen es unter den Bedingungen der **GNU General Public License, Version 3** oder (nach Ihrer Wahl) jeder späteren Version weitergeben und verändern – auch gewerblich. Wer eine veränderte Version weitergibt, muss deren Quellcode ebenfalls unter der GPL offenlegen. Auto-Shutdown wird ohne jede Gewährleistung bereitgestellt. Den vollständigen Text finden Sie in [LICENSE](LICENSE).
