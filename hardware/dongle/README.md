# Dongle case (battery version)

A three-part printed case for a ZMK dongle with a screen: Waveshare 1.69" Touch LCD,
Seeed XIAO nRF52840 and a 500 mAh LiPo (Adafruit 1578, 29 × 36 × 4.75 mm).
Outside: 37.5 × 45.5 × 25.5 mm plus a 12 mm stand fin; leans back 15°.

| Part | File | What it does |
|---|---|---|
| Body | `stl/body.stl` | Front window, side USB-C opening |
| Frame | `stl/frame.stl` | Presses the screen against the front; battery pocket behind |
| Lid | `stl/lid.stl` | Push-fit back: XIAO rails, frame pillars, reset pin hole, stand |

Assembly, front to back: screen into the body (glass first), frame, battery into the
frame's pocket, XIAO on the lid's rails (component side to the lid, USB-C to the right),
then push the lid in. A strip of foam or double-sided tape on the battery and the XIAO
stops rattles. Charging and flashing are through the XIAO's own USB-C on the right side.
Reset: paperclip through the hole in the lid. The Prospector firmware needs its
rotate-180 option, because the screen's wide bezel is at the bottom.

Printing: MJF or SLS nylon (PA12) needs no supports and suits the stand fin. On an FDM
printer, print the lid with supports under the fin.

## Fit check

`dongle_case.py` builds the case with build123d around solid models of the bought parts
(the screen is Waveshare's own V2 STEP model, not included here: download
`1_69inch-touch-lcd-module-3d-V2.zip` from the Waveshare wiki), checks every pair of
parts for overlap and exports the STLs:

    uv venv -p 3.12 cadenv && VIRTUAL_ENV=cadenv uv pip install build123d
    cadenv/bin/python dongle_case.py stl/ path/to/1_69inch-touch-lcd-module-3d-V2.stp

Last run: no overlaps. Tightest gap 0.09 mm (battery in its pocket); USB-C socket 0.3 mm
inside the side wall. Still to confirm on a real print: the XIAO reset-button position
(read from Seeed's drawing, ±1 mm, so the hole is 3.2 mm) and which way the screen's
cable leaves its connector (the frame has a notch below it either way).
