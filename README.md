# Argotherm 1.26.0 – Rust port

## Anti-lag, overlay et menu

- Vue réduite : seuls CPU et GPU sont lus. Carte mère, RAM, disques et Corsair ne le sont qu'en vue développée.
- Fenêtre inactive : lectures espacées (5 fois l'intervalle, au moins 2,5 s). Réglable : Réglages > Général > Anti-lag.
- Pont capteurs et fil de lecture en priorité basse, PresentMon en priorité « idle ».
- Overlay FPS : fenêtre Windows à alpha par pixel, indépendante de la fenêtre principale.
- Menu : cinq onglets, retour par « Valeurs » ou Échap.
- Options désactivées par défaut : courbes d'historique, alertes de température, températures dans l'overlay,
  verrouillage de l'overlay, raccourci Ctrl+Alt+F.

## Build on Windows
Double-click `COMPILER.bat`: it checks the tools, builds, and opens `Distribution\` with the installer.

Install [Rust](https://rustup.rs) (MSVC toolchain) and the .NET 10 SDK, then in this folder:

    cargo run -p xtask -- build    # BUILD\Argotherm.exe and its files
    cargo run -p xtask -- run      # build if needed, start as administrator
    cargo run -p xtask -- dist     # Distribution\Installer.Argotherm.<version>.exe
    cargo run -p xtask -- clean

`cargo run -p xtask` alone shows a menu. The version number lives only in `Cargo.toml`.

## Layout
| Folder | Contents |
|---|---|
| `core` | sensor selection, rows, settings, themes, Corsair protocol, FPS maths (tested: `cargo test -p argotherm-core`) |
| `app` | window, menu, tray, FPS overlay, autostart, logs |
| `installer`, `uninstaller` | replace the two C# programs |
| `xtask` | replaces the `.bat` files and the `.ps1` |
| `bridge` | the only C# left: dumps LibreHardwareMonitor readings as JSON |

LibreHardwareMonitor is a .NET library with no Rust equivalent, hence the bridge. It holds no logic.

## Status

Version du 30/12 : l'exécutable Windows a été lancé sous Wine avec un faux module capteurs et un faux PresentMon
(barre ajustée, menu, overlay transparent et déplaçable, FPS, raccourci, rythme des lectures). Le matériel réel,
le vrai PresentMon et le ressenti clavier n'ont pas pu être testés.

* Done on Linux: unit tests, screenshots of the window with invented data, cross-build of the app, installer and uninstaller.
* **Not done:** nothing has run on Windows. `bridge/Program.cs` has **never been compiled** (NuGet was blocked).
* `xtask dist` has not completed once, because its first step is the bridge.

## Not ported or different
* The interface is redrawn with egui: same modes, skins and thresholds, but not pixel-identical. The menu opens inside the window.
* Sensor fallbacks without LibreHardwareMonitor (ACPI thermal zone) and the WMI disk health fallback (`MSFT_PhysicalDisk`).
* Board and CPU names come from the registry instead of WMI.
* Pinned window is not re-asserted on top after sleep; no off-screen position correction.
* `--trace` is gone. `--debug` saves the first raw reading to `%APPDATA%\Argotherm\logs\releve.json`.
* A detached FPS window may stop updating while the main window is hidden in the tray.
* The C# About window is reduced to a version line.

## Kept as in C#, but looks like a bug
When motherboard probes have generic names (`Temperature #1…#3`), the fallback removes each used probe
*and* still picks by position, so Chipset gets #3 and VRM stays empty. See the test
`motherboard_ordinal_fallback_matches_csharp`.

## First run on your PC
1. `build` succeeds (this compiles the bridge for the first time).
2. CPU, GPU, board, fan and disk values match the C# version.
3. Corsair AIO, if you have one, with iCUE closed.
4. FPS in a game, attached and detached.
5. Tray, autostart after a reboot.
6. `dist`, then install over the old version and uninstall. Keep a copy of the C# installer to roll back.

If a value is wrong, run with `--debug` and send `releve.json`.

## Mises à jour

Au démarrage, Argotherm regarde la dernière publication de
https://github.com/N3MTV/Argotherm/releases et propose de la télécharger et de l'installer
(désactivable dans Réglages → Aide → Mises à jour).

Pour publier une version :

1. Augmenter `version` dans `Cargo.toml`, puis lancer `COMPILER.bat`.
2. Créer une release avec une étiquette numérotée (`v1.26.0`).
3. Y joindre `Distribution\Installer.Argotherm.<version>.exe` et la publier comme « latest »
   (ni brouillon ni pré-version).
