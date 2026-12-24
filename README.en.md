# Auto-Shutdown

[🇩🇪 Deutsch](README.md) · 🇬🇧 English

A small Windows tool written in Rust that runs in the notification area (tray):
at the configured time a countdown window appears. If it is not confirmed in time with
**“Keep PC on”**, the PC shuts down.

## Download

The ready-made `auto-shutdown.exe` is available under
[**Releases**](https://github.com/areadox/shutdowntimer/releases/latest).
Download it, put it anywhere you like and start it – no installation needed.

> The .exe is not signed. Windows SmartScreen may show a warning on first start –
> “More info” → “Run anyway”.

## Features

The interface is available in German and English. By default it follows the Windows
language; you can change it in the settings window.

- **Tray icon** with tooltip (“Next prompt: today 23:00”)
- **Left-click** opens the settings, **right-click** the menu:
  - Prompt active (on/off)
  - End repeats for today (only visible if a repeat is pending)
  - Skip next prompt
  - Test prompt (15-second countdown, does not shut down)
  - Settings …
  - Quit
- **Settings window**
  - Time of the prompt
  - Warning time in seconds (10–3600)
  - Ask again after X minutes if “Keep on” was chosen (0 = not until the next day)
  - Prompt active
  - Force programs to close (`shutdown /f` – unsaved data is lost)
  - Start with Windows (entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`)
  - Language: automatic (follows Windows), Deutsch or English
- **Countdown window** always on top, with remaining time and progress bar
  (red during the last 10 seconds). Buttons:
  - **Keep on (X min)** – PC stays on, asks again after X minutes
  - **Don't ask again today** – PC stays on, the repeats are cancelled;
    the next prompt appears at the next regular time
  - **Shut down now**

  If “Ask again afterwards” is set to 0, there are only “Keep PC on” and “Shut down now”.
- If the PC was in standby at the scheduled time, the prompt is not made up for
  (5 minutes' grace) but moved to the next scheduled time
- Single instance: starting it a second time opens the settings of the running instance
- Embedded program icon, modern Windows controls, DPI support

Settings are saved in `%APPDATA%\AutoShutdown\einstellungen.ini`.

## Building

Requirement: Rust with the MSVC toolchain (Visual Studio Build Tools incl. Windows SDK).

```powershell
cargo build --release
```

The finished file is `target\release\auto-shutdown.exe` and can be copied
anywhere (no installation needed).

### Publishing a new release

The version is increased by one with every release (0.2.1, 0.2.2, …):

1. Increase the version in `Cargo.toml` and `res/app.rc`, update `Cargo.lock`
   (`cargo check` is enough).
2. Commit and push to `main`.

If a push changes the version in `Cargo.toml`, GitHub Actions automatically builds the .exe,
creates the tag `v<Version>` and publishes the release (`.github/workflows/release.yml`).
Pushes without a new version do not trigger a release. It can also be done manually via
**Actions → Release → Run workflow**.

## Project structure

```
shutdowntimer/
├─ .github/workflows/release.yml   builds the .exe and creates the release
├─ Cargo.toml
├─ build.rs            embeds the resources into the .exe
├─ res/
│  ├─ app.rc           resource script (icon, manifest, file info)
│  ├─ app.manifest     modern controls + DPI
│  └─ icon.ico         program icon
├─ src/main.rs         program (pure Win32 API via windows-sys)
└─ src/sprache.rs      language selection (German/English)
```

## Notes

- A shutdown that has already been triggered can be cancelled (while still possible) with `shutdown /a`.
- In games running in exclusive fullscreen mode the countdown window may be hidden – in
  borderless window mode it reliably appears in the foreground.

## Support

If the program helps you, I'd appreciate a coffee: [ko-fi.com/areadox](https://ko-fi.com/areadox) – voluntary, no strings attached.

## Licence

Copyright (C) 2026 areadox

Auto-Shutdown is free software: you may redistribute and modify it under the terms of the **GNU General Public License, version 3** or (at your option) any later version – also commercially. Anyone who distributes a modified version must also publish its source code under the GPL. Auto-Shutdown is provided without any warranty. You can find the full text in [LICENSE](LICENSE).
