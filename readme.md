# totem-paul

Custom ZMK firmware for the [TOTEM](https://github.com/GEIGEIGEIST/TOTEM) split keyboard.

## Layout

Colemak DHm with Mac-ordered home-row mods and 5 layers: BASE, NAV, NUM, SYM and MOUSE.

![Totem keymap](keymap-drawer/totem.svg)

The diagram is drawn from `config/totem.keymap` by [keymap-drawer](https://github.com/caksoylar/keymap-drawer). The *Draw keymap* GitHub Action redraws it whenever the keymap changes. Home-row keys show the letter with the modifier underneath (⌘ ⌥ ⌃ ⇧). Thumb keys show the key and the layer they hold. Combos are drawn between the keys that trigger them.

## ZMK Studio

The left half has [ZMK Studio](https://zmk.studio) enabled for changing keys without reflashing. Connect the left half by USB and open zmk.studio in Chrome. To unlock, hold the left outer thumb (DEL/NUM) and tap Q. Changes made in Studio are stored on the keyboard, not in this repo, so copy anything worth keeping into `config/totem.keymap`.

Shield files in `config/boards/shields/totem/` come from [GEIGEIGEIST/zmk-config-totem](https://github.com/GEIGEIGEIST/zmk-config-totem). The physical layout used by Studio and the diagram comes from GEIST's QMK/Vial `keyboard.json`.

## Building

Push to GitHub. GitHub Actions builds firmware automatically.

Download `.uf2` files from the Actions tab > latest run > Artifacts.

## Flashing

1. Connect one half via USB
2. Double-tap the reset button to enter bootloader mode
3. Drag the appropriate `.uf2` file onto the USB mass storage device that appears
4. Repeat for the other half

## Features

- Mouse key emulation
- Bluetooth with increased TX power
- Home-row mods (tap-preferred, 170ms tapping term)
- ESC combo (Q+W)

## Tools (`tools/`)

A Rust workspace with shared crates and the `totem` command-line tool. Build it with `cargo build --release --manifest-path tools/Cargo.toml`; the binary is `tools/target/release/totem`.

| Command | What it does |
|---|---|
| `totem status` | Keyboard on USB, flashing drive, Studio port, battery levels, latest GitHub build vs your local copy |
| `totem keymap show [--layer NAME]` | Draws each layer in the terminal with tap and hold labels, and lists the combos |
| `totem firmware fetch` | Downloads the latest successful build into `firmware/<branch>-<sha>/` |
| `totem halves register left\|right` | Remembers which USB serial is which half (stored in `~/.config/totem/`, never in the repo) |
| `totem flash left\|right` | Checks the file is nRF52840 firmware, waits for the flashing drive, refuses the wrong half, flashes |
| `totem check minecraft [--instance NAME]` | Checks every Minecraft key binding can be pressed cleanly on the GAME layer (or BASE until GAME exists) |
| `totem diff` / `totem pull [--dry-run]` | Reads the live keymap over ZMK Studio, compares it with `config/totem.keymap`, and writes Studio changes back |

The typing trainer has been ported to Rust as `tools/target/release/totem-trainer` (run it from the repo). It draws the keyboard from `config/totem.keymap`, so the picture always matches the firmware, and its Layers screen is a reference card for every layer. The original Go version in `trainer/` stays until the Rust one has been tried for real.

Crates: `zmk-keymap` (read and write `.keymap`), `zmk-layout` (physical layout), `uf2-flash` (flashing drive and UF2 checks), `zmk-ble` (battery over Bluetooth), `zmk-studio` (ZMK Studio protocol over USB).

Bluetooth from WezTerm or Terminal.app doesn't work: those apps don't declare Bluetooth use, so macOS blocks it without asking. Run `totem status` from iTerm or Ghostty, or use the ZMK Battery Bar app.
