# UpFPS

[Русский](README.md) · **English** · [Español](README.es.md)

A free Windows 10/11 app that gets your PC ready for gaming. One window for one-click game mode, background apps, drivers, Windows and in-game settings, mouse and headset battery and lighting, temperatures, and an honest before/after FPS test.

**[Download the latest version](../../releases/latest)** — the `UpFPS_…_x64-setup.exe` file. The installer asks for the language; you can switch it later at the bottom of the side menu.

- No sign-up, no accounts.
- No ads. The one exception is the "VPN" section about the author's own service. No pop-ups.
- No hidden installs or bundled "partner" software.
- Changes nothing until you press a button, and every change can be undone.
- Open source, GPL-3.0.

## What it does

- **Game mode.** Closes background clutter, switches on the High performance power plan and Windows Game Mode, turns off background game video recording (Xbox Game Bar). After you play, it puts everything back and reopens the apps it closed. Can turn on by itself when a game from the list starts.
- **Processes.** Shows heavy apps. System processes, anti-cheats (Vanguard, EAC, BattlEye, FACEIT) and antivirus software are never shown and never closed.
- **Drivers.** Sorts devices into "critical", "recommended" and "leave alone". Installs drivers from Windows Update and creates a restore point first. For graphics cards it links to the NVIDIA, AMD or Intel website.
- **Windows settings.** Monitor refresh rate, power plan, Game Mode, background game video recording, hardware-accelerated GPU scheduling and more. Each setting says what it really does, gives advice for this PC and has a "Revert" button.
- **Game settings.** Three levels — Max FPS, Balanced and Quality — for CS2, Fortnite, Dota 2, Deadlock, Rust, War Thunder, GTA V and Minecraft. Edits the settings file only while the game is closed and keeps a backup first. For Valorant it only advises what to set in the menu: UpFPS doesn't touch the files of a game protected by Vanguard. In Minecraft it warns about mods and resource packs that get you banned on servers.
- **Devices.** Battery for Logitech mice, wireless headsets and Bluetooth devices, mouse DPI and polling rate, lighting via OpenRGB.
- **Monitoring.** CPU and GPU load and temperature, memory, ping to game servers, a before/after FPS test with a picture you can share.
- **PC readiness.** One check across everything. If there's nothing to fix, it says so.

## Why it needs administrator rights

Without them Windows won't let it close some background apps, measure FPS (PresentMon), install a driver, change GPU scheduling or read the CPU temperature. Permission is asked once, during installation. After that the app starts without the "Do you want to allow this app to make changes?" prompt.

## What it sends over the internet

- Ping to Valve servers (Stockholm, Warsaw, Frankfurt, Vienna, Amsterdam) — a plain ICMP request with no data about you.
- Driver search in Windows Update, done by Windows itself.
- An UpFPS update check on upfps.com, or on GitHub if the site doesn't respond. Updates are installed only when you press the button.
- The "VPN" section connects to servers only if you paste your own key.
- "Challenge a friend" sends nothing: the run is stored in the link you share.
- The player leaderboard gets data only when you press "Send" in the "Submit to leaderboard" window: the game, run length, average FPS and 1% low before/after, your nickname and review (if any), graphics type (integrated / laptop / desktop) and a random install ID, so a new result replaces your previous one. No email needed. Every entry is reviewed by the author.

Nothing else: no statistics, no reports.

## CPU temperature

Windows doesn't expose the CPU temperature without a driver — AIDA64, HWiNFO and CPU-Z load their own drivers for this too. UpFPS uses [PawnIO](https://pawnio.eu/), an open driver that LibreHardwareMonitor and FanControl switched to instead of the vulnerable WinRing0. It is installed only if you agree — with a checkbox in the installer (unchecked by default) or a button in "Monitoring" — and removed there too; uninstalling UpFPS asks whether to remove it as well. UpFPS only calls its sensor read.

## Third-party components

| Component | Purpose | License |
| --- | --- | --- |
| [PresentMon](https://github.com/GameTechDev/PresentMon) (Intel) | FPS measurement | MIT |
| [OpenRGB](https://openrgb.org/) 1.1 | lighting | GPL-2.0 |
| [HeadsetControl](https://github.com/Sapd/HeadsetControl) 4.3.0 | headset battery | GPL-3.0 |
| [Xray-core](https://github.com/XTLS/Xray-core) and Wintun | "VPN" section | MPL-2.0, Wintun — its own license |
| [qrcode](https://github.com/soldair/node-qrcode) 1.5.4 and dijkstrajs 1.0.3 | QR code on the challenge card | MIT |
| [PawnIO](https://pawnio.eu/) 2.2.0 and PawnIO.Modules | CPU temperature | installer redistributed unmodified with the author's permission; modules — LGPL-2.1 |

License texts and source links are in `src-tauri/binaries/`, and in the `licenses` folder after installation.

## Building

You need Rust (MSVC), Visual Studio Build Tools with C++, Node.js LTS and WebView2.

```
npm install
npm run tauri dev     # development
npm run tauri build   # installer
```

Translations: `src/i18n/en.json` and `src/i18n/es.json` (Russian text → translation); check them with `python -X utf8 scripts/i18n.py check`.

## License

[GPL-3.0](LICENSE).
