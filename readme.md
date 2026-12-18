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
