"""Battery dongle case for a Waveshare 1.69" Touch LCD + Seeed XIAO nRF52840 + 500 mAh LiPo.

Coordinates: mm. +Z is the front (the screen faces +Z), +Y up, +X to the right
(seen from the front). The screen's own 3D model (Waveshare, V2) is used as-is,
rotated 180 deg so the wide bottom bezel ("chin") is at the bottom.

Parts to print: body (front shell), frame (holds the screen in, battery pocket
behind it), lid (back cover with the XIAO rails and the stand fin).
"""
import sys
from pathlib import Path
from build123d import (Pos, Rot, Box, Cylinder, Plane, Polygon, RectangleRounded,
                       SlotOverall, extrude, import_step, export_stl, Compound)

OUT = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
STEP = Path(sys.argv[2])

# --- bought parts (from datasheets / the screen's 3D model) -------------------
GLASS_W, GLASS_H, GLASS_R = 33.13, 41.13, 7.0      # touch glass outline
GLASS_FRONT = 3.8                                   # z of the glass front in the model
SCREEN_CY = 1.275                                   # glass centre y after the 180 deg turn
VA_W, VA_Y0, VA_Y1, VA_R = 28.27, -13.92, 19.01, 5.15   # visible area
BAT = (29.0, 36.0, 4.75)                            # Adafruit 1578, 500 mAh, w x h x t
XIAO_L, XIAO_W, XIAO_T = 21.0, 17.8, 1.2            # PCB, USB-C on one short edge
USB_W, USB_H, USB_L, USB_OVER = 8.94, 3.16, 7.35, 1.2

# --- case parameters ----------------------------------------------------------
WALL, FRONT_WALL, LID_T = 1.935, 1.6, 1.6
FIT = 0.25            # glass to cavity, per side
LID_FIT = 0.12        # lid to cavity, per side (snug push fit)
FRAME_FIT = 0.20      # frame to cavity, per side
CAV_W, CAV_H, CAV_R = GLASS_W + 2 * FIT, GLASS_H + 2 * FIT, GLASS_R + FIT
OUT_W, OUT_H, OUT_R = CAV_W + 2 * WALL, CAV_H + 2 * WALL, CAV_R + WALL

Z_FRONT = GLASS_FRONT + FRONT_WALL        # outside of the front face
Z_PCB_BACK = -3.0                         # back of the screen PCB (model)
Z_SCREEN_DEEPEST = -7.2                   # connector on the screen's back (model)
Z_FLOOR_FRONT = Z_SCREEN_DEEPEST - 0.5    # frame floor starts 0.5 mm behind it
Z_FLOOR_BACK = Z_FLOOR_FRONT - 0.8
Z_BAT_FRONT = Z_FLOOR_BACK - 0.1
Z_BAT_BACK = Z_BAT_FRONT - BAT[2]
Z_FRAME_BACK = Z_BAT_BACK - 0.1
Z_XIAO_FRONT = Z_FRAME_BACK - 0.3          # pads side of the XIAO faces the battery
Z_XIAO_TOP = Z_XIAO_FRONT - XIAO_T          # component side faces the lid
Z_LID_IN = Z_XIAO_TOP - USB_H - 0.35
Z_BACK = Z_LID_IN - LID_T
DEPTH = Z_FRONT - Z_BACK

# XIAO placement: USB-C at the right wall, centred on the screen
USB_FACE_X = CAV_W / 2 - 0.3
XIAO_X1 = USB_FACE_X - USB_OVER
XIAO_X0 = XIAO_X1 - XIAO_L
XIAO_Y0, XIAO_Y1 = SCREEN_CY - XIAO_W / 2, SCREEN_CY + XIAO_W / 2
USB_CZ = Z_XIAO_TOP - USB_H / 2
RESET = (XIAO_X1 - 2.9, XIAO_Y0 + 2.6)      # from the XIAO top-side drawing


def rr(w, h, r, cx=0.0, cy=0.0, z0=0.0, depth=1.0):
    return Pos(cx, cy, z0) * extrude(RectangleRounded(w, h, r), depth)


def box(x0, x1, y0, y1, z0, z1):
    return Pos((x0 + x1) / 2, (y0 + y1) / 2, (z0 + z1) / 2) * Box(x1 - x0, y1 - y0, z1 - z0)


# --- body ---------------------------------------------------------------------
body = rr(OUT_W, OUT_H, OUT_R, 0, SCREEN_CY, Z_BACK, DEPTH)
body -= rr(CAV_W, CAV_H, CAV_R, 0, SCREEN_CY, Z_BACK - 1, GLASS_FRONT - Z_BACK + 1)
body -= rr(VA_W + 1.2, (VA_Y1 - VA_Y0) + 1.2, VA_R + 0.6, 0, (VA_Y0 + VA_Y1) / 2,
           GLASS_FRONT - 0.5, FRONT_WALL + 1)
usb_plane = Plane.YZ
body -= Pos(CAV_W / 2 - 0.5, SCREEN_CY, USB_CZ) * extrude(usb_plane * SlotOverall(9.6, 3.9), WALL + 1)
body -= Pos(OUT_W / 2 - 1.0, SCREEN_CY, USB_CZ) * extrude(usb_plane * SlotOverall(12.4, 6.6), 2)

# --- frame (screen retainer + battery pocket) -----------------------------------
fw, fh, fr = CAV_W - 2 * FRAME_FIT, CAV_H - 2 * FRAME_FIT, CAV_R - FRAME_FIT
frame = rr(fw, fh, fr, 0, SCREEN_CY, Z_FRAME_BACK, Z_PCB_BACK - Z_FRAME_BACK)
# open middle in front of the floor: clears connector, ribbon and the 4 corner posts,
# leaving a ring that presses on the screen PCB's edge
frame -= rr(27.1, 34.45, 2.0, 0, 1.225, Z_FLOOR_FRONT, Z_PCB_BACK - Z_FLOOR_FRONT + 0.01)
# notch for the cable plug / wires leaving the screen's connector downwards
frame -= box(-9.8, 9.8, -25, -10, Z_FLOOR_FRONT, Z_PCB_BACK + 0.01)
# wire slots through the floor, either side of the battery
for sx in (-1, 1):
    frame -= box(sx * 11.6 - 1.6, sx * 11.6 + 1.6, -10, 10, Z_FLOOR_BACK - 0.01, Z_FLOOR_FRONT + 0.01)
# battery pocket (open at the back) and a notch for its lead at the top
frame -= rr(BAT[0] + 1.0, BAT[1] + 1.0, 1.5, 0, SCREEN_CY, Z_FRAME_BACK - 0.01, Z_FLOOR_BACK - Z_FRAME_BACK + 0.01)
frame -= box(-3, 3, SCREEN_CY + BAT[1] / 2, 30, Z_FRAME_BACK - 0.01, Z_BAT_FRONT)

# --- lid (back cover, XIAO rails, stand fin) ------------------------------------
lid = rr(CAV_W - 2 * LID_FIT, CAV_H - 2 * LID_FIT, CAV_R - LID_FIT, 0, SCREEN_CY, Z_BACK, LID_T)
rail_h = Z_XIAO_TOP - Z_LID_IN
for y0, y1 in ((XIAO_Y0, XIAO_Y0 + 1.0), (XIAO_Y1 - 1.0, XIAO_Y1)):
    lid += box(XIAO_X0 + 1.0, XIAO_X1 - 4.5, y0, y1, Z_LID_IN - 0.01, Z_XIAO_TOP)
lid += box(XIAO_X0 - 1.2, XIAO_X0 - 0.2, XIAO_Y0 + 1.5, XIAO_Y1 - 1.5, Z_LID_IN - 0.01, Z_XIAO_TOP + 0.95)
lid -= Pos(RESET[0], RESET[1], Z_BACK + LID_T / 2) * Cylinder(1.6, LID_T + 1)
# four pillars that press the frame (and so the screen) forward when the lid is in
for sx in (-1, 1):
    for sy in (-1, 1):
        cy = SCREEN_CY + sy * 12.5
        lid += box(min(sx * 15.2, sx * 16.4), max(sx * 15.2, sx * 16.4), cy - 1.5, cy + 1.5, Z_LID_IN - 0.01, Z_FRAME_BACK)
# stand fin: device leans back 15 deg, resting on the front-bottom edge and the fin tip
import math
lean = math.tan(math.radians(15))
y_bottom = SCREEN_CY - OUT_H / 2
fin_len = 12.0
tip_z = Z_BACK - fin_len
y_at = lambda z: y_bottom + (Z_FRONT - z) * lean
fin_pts = [(y_at(Z_BACK), Z_BACK + 0.01), (y_at(tip_z), tip_z), (y_at(tip_z) + 5.5, tip_z), (SCREEN_CY + 4.5, Z_BACK + 0.01)]
lid += Pos(-10, 0, 0) * extrude(Plane.YZ * Polygon(*fin_pts, align=None), 20)

# --- bought parts as solids, for the fit check ----------------------------------
screen = Rot(0, 0, 180) * import_step(STEP)
battery = box(-BAT[0] / 2, BAT[0] / 2, SCREEN_CY - BAT[1] / 2, SCREEN_CY + BAT[1] / 2, Z_BAT_BACK, Z_BAT_FRONT)
xiao_pcb = box(XIAO_X0, XIAO_X1, XIAO_Y0, XIAO_Y1, Z_XIAO_TOP, Z_XIAO_FRONT)
xiao_usb = box(USB_FACE_X - USB_L, USB_FACE_X, SCREEN_CY - USB_W / 2, SCREEN_CY + USB_W / 2, Z_XIAO_TOP - USB_H, Z_XIAO_TOP)
xiao_can = box(XIAO_X0 + 0.3, XIAO_X1 - 7.0, XIAO_Y0 + 1.2, XIAO_Y1 - 1.2, Z_XIAO_TOP - 2.3, Z_XIAO_TOP)
xiao_rst = box(RESET[0] - 0.8, RESET[0] + 0.8, RESET[1] - 0.8, RESET[1] + 0.8, Z_XIAO_TOP - 1.0, Z_XIAO_TOP)
xiao = xiao_pcb + xiao_usb + xiao_can + xiao_rst

printed = {"body": body, "frame": frame, "lid": lid}
bought = {"screen": screen, "battery": battery, "xiao": xiao}

print(f"Outside: {OUT_W:.1f} wide x {OUT_H:.1f} tall x {DEPTH:.1f} deep (+{fin_len:.0f} mm stand fin)")
print(f"Stack (z): front {Z_FRONT:.2f} | glass {GLASS_FRONT} | screen back {Z_SCREEN_DEEPEST} | battery {Z_BAT_FRONT:.2f}..{Z_BAT_BACK:.2f} | XIAO {Z_XIAO_FRONT:.2f}..{Z_XIAO_TOP - USB_H:.2f} | lid {Z_LID_IN:.2f}..{Z_BACK:.2f}")

# --- fit check: every pair must not overlap ------------------------------------
pairs, bad = [], 0
names = list(printed) + list(bought)
allp = {**printed, **bought}
for i, a in enumerate(names):
    for b in names[i + 1:]:
        if a in bought and b in bought and {a, b} != {"battery", "xiao"} and {a, b} != {"screen", "battery"}:
            continue
        v = (allp[a] & allp[b]).volume if (allp[a] & allp[b]) else 0.0
        try:
            d = allp[a].distance_to(allp[b])
        except Exception:
            d = float("nan")
        ok = v < 1e-3
        bad += not ok
        print(f"  {'OK ' if ok else 'CLASH'} {a:7s} vs {b:7s}  overlap {v:8.3f} mm3   closest gap {d:5.2f} mm")
print("FIT CHECK:", "PASS" if bad == 0 else f"FAIL ({bad} clashes)")

for n, s in {**printed, **bought}.items():
    export_stl(s, str(OUT / f"{n}.stl"), tolerance=0.02, angular_tolerance=0.2)
for n, s in printed.items():
    print(f"  {n}: {s.volume / 1000:.2f} cm3")
