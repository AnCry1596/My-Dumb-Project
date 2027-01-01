"""Build a populated 3D B-Rep STEP model of the SmartDoor Carrier PCB (90 x 70 x 1.6 mm).

Coordinates match pcb/smartdoor.kicad_pcb directly (KiCad +Y down is mapped to CAD -Y
so the 3D top view matches the 2D PCB layout identically).
"""

from build123d import *

BOARD_W = 90.0
BOARD_H = 70.0
BOARD_T = 1.6
CORNER_R = 2.0


def kxy(kx: float, ky: float) -> tuple[float, float]:
    """Convert KiCad top-left (X right, Y down) mm to 3D bottom-left (X right, Y up)."""
    return (kx, BOARD_H - ky)


def colored_box(w: float, d: float, h: float, kx: float, ky: float, z0: float, color: Color, label: str, rot_z: float = 0.0) -> Solid:
    cx, cy = kxy(kx, ky)
    s = Solid.make_box(w, d, h).move(Location((-w / 2.0, -d / 2.0, 0.0)))
    if abs(rot_z) > 1e-3:
        s = s.rotate(Axis.Z, rot_z)
    s = s.move(Location((cx, cy, z0)))
    s.color = color
    s.label = label
    return s


def colored_cyl(r: float, h: float, kx: float, ky: float, z0: float, color: Color, label: str) -> Solid:
    cx, cy = kxy(kx, ky)
    s = Solid.make_cylinder(r, h).move(Location((cx, cy, z0)))
    s.color = color
    s.label = label
    return s


solids: list[Solid] = []

# 1. Green FR-4 PCB Substrate with 2 mm rounded corners and 4 x M3 (3.2 mm) mounting holes
with BuildPart() as pcb_bp:
    with BuildSketch(Plane.XY):
        RectangleRounded(BOARD_W, BOARD_H, CORNER_R)
    extrude(amount=BOARD_T)
    for hx, hy in [(4.5, 4.5), (85.5, 4.5), (4.5, 65.5), (85.5, 65.5)]:
        cx, cy = kxy(hx, hy)
        with Locations((cx - BOARD_W / 2.0, cy - BOARD_H / 2.0, BOARD_T)):
            Hole(radius=1.6, depth=BOARD_T)

pcb_solid = pcb_bp.part.locate(Pos(BOARD_W / 2.0, BOARD_H / 2.0, 0.0))
pcb_solid.color = Color(0.08, 0.42, 0.22)
pcb_solid.label = "PCB_FR4_90x70mm"
solids.append(pcb_solid)

# 2. ESP32 DevKit V1 (30-Pin) — Dual 1x15 female headers + DevKit PCB + WROOM-32 shield can + micro-USB
header_color = Color(0.12, 0.12, 0.14)
devkit_pcb_color = Color(0.10, 0.12, 0.18)
shield_color = Color(0.75, 0.77, 0.80)
usb_metal = Color(0.72, 0.74, 0.78)

# Two 1x15 female header strips (length 38.1 mm, width 2.54 mm, height 8.5 mm)
solids.append(colored_box(38.1, 2.54, 8.5, 28.0 + 17.78, 25.0, BOARD_T, header_color, "U1_Socket_Top"))
solids.append(colored_box(38.1, 2.54, 8.5, 28.0 + 17.78, 50.4, BOARD_T, header_color, "U1_Socket_Bot"))
# ESP32 DevKit PCB seated atop headers (51.5 x 28.0 x 1.6 mm)
esp_z = BOARD_T + 8.5
solids.append(colored_box(51.5, 28.0, 1.6, 28.0 + 19.25, 37.7, esp_z, devkit_pcb_color, "U1_ESP32_DevKit_PCB"))
# ESP-WROOM-32 metal RF shield can (18 x 16 x 3.2 mm) + PCB antenna zone on right
solids.append(colored_box(18.0, 16.0, 3.2, 57.5, 37.7, esp_z + 1.6, shield_color, "U1_WROOM32_Shield"))
# Micro-USB receptacle on left edge of DevKit
solids.append(colored_box(5.5, 7.5, 2.6, 24.5, 37.7, esp_z + 1.6, usb_metal, "U1_MicroUSB"))

# 3. LCD 1602 1x16 Female Header (J1: pin1 at 25.0, pin16 at 63.1 -> center 44.05, y=7.5)
solids.append(colored_box(40.8, 2.54, 8.5, 44.05, 7.5, BOARD_T, header_color, "J1_LCD1602_Header"))

# 4. 10k Contrast Trimmer Pot (RV1: 3362P blue body 7x7x5 mm at 15.5, 11.5)
solids.append(colored_box(7.0, 7.0, 5.0, 15.5, 11.5, BOARD_T, Color(0.10, 0.35, 0.78), "RV1_10k_ContrastPot"))
solids.append(colored_cyl(1.6, 0.8, 15.5, 11.5, BOARD_T + 5.0, Color(0.92, 0.92, 0.92), "RV1_Dial"))

# 5. USB-C 6-pin Power Receptacle (J4 at 4.0, 26.0)
solids.append(colored_box(7.3, 8.9, 3.2, 3.8, 26.0, BOARD_T, usb_metal, "J4_USBC_5V"))

# 6. 2-pin 5.08 mm Green Screw Terminal (J5 at 6.5, 44.5)
solids.append(colored_box(7.6, 10.16, 10.0, 6.5, 44.5, BOARD_T, Color(0.08, 0.55, 0.25), "J5_5V_ScrewTerminal"))

# 7. Electrolytic Bulk Capacitor 100uF/16V (C1 at 19.5, 19.5, D=6.3 mm, H=7.5 mm)
solids.append(colored_cyl(3.15, 7.5, 19.5, 19.5, BOARD_T, Color(0.14, 0.14, 0.18), "C1_100uF_Bulk"))
solids.append(colored_cyl(2.8, 0.3, 19.5, 19.5, BOARD_T + 7.5, shield_color, "C1_TopCap"))

# 8. Active Buzzer 12mm (BZ1 at 15.0, 61.0, D=12 mm, H=9.5 mm)
solids.append(colored_cyl(6.0, 9.5, 15.0, 61.0, BOARD_T, Color(0.10, 0.10, 0.12), "BZ1_ActiveBuzzer_5V"))

# 9. Tactile Setup/BOOT Button (SW1 at 54.0, 61.5, 6x6x3.5 mm + actuator)
solids.append(colored_box(6.0, 6.0, 3.5, 54.0, 61.5, BOARD_T, Color(0.22, 0.22, 0.25), "SW1_SetupButton_Body"))
solids.append(colored_cyl(1.75, 2.0, 54.0, 61.5, BOARD_T + 3.5, Color(0.12, 0.12, 0.14), "SW1_Actuator"))

# 10. JST-XH 3-Pin Shrouded Hall Sensor Connector (J6: pin1 at 67.0 -> center 69.5, y=62.5)
solids.append(colored_box(9.9, 5.75, 7.0, 69.5, 62.5, BOARD_T, Color(0.92, 0.91, 0.87), "J6_Hall_A3144_JST"))

# 11. 1x3 2.54 mm Relay/Servo Pin Header (J7: pin1 at 39.5 -> center 42.04, y=64.0)
solids.append(colored_box(7.62, 2.54, 2.5, 42.04, 64.0, BOARD_T, header_color, "J7_RelayServo_Base"))
for idx in range(3):
    solids.append(colored_box(0.64, 0.64, 6.0, 39.5 + idx * 2.54, 64.0, BOARD_T + 2.5, Color(0.85, 0.70, 0.22), f"J7_Pin{idx+1}"))

# 12. Key SMD Semis & Passives (D1, D2, F1, D4, Q1, D3, D5, R1..R9, C2..C6)
smd_black = Color(0.13, 0.13, 0.15)
smd_tan = Color(0.62, 0.45, 0.25)
solids.append(colored_box(4.5, 2.6, 2.1, 13.5, 33.0, BOARD_T, smd_black, "D1_SS34"))
solids.append(colored_box(4.5, 2.6, 2.1, 14.5, 39.5, BOARD_T, smd_black, "D2_SS34"))
solids.append(colored_box(3.2, 1.6, 1.0, 19.5, 36.2, BOARD_T, Color(0.75, 0.65, 0.20), "F1_1A_PTC", rot_z=90.0))
solids.append(colored_box(2.7, 1.6, 1.1, 23.0, 61.0, BOARD_T, smd_black, "D4_1N4148W", rot_z=90.0))
solids.append(colored_box(2.9, 1.3, 1.0, 28.2, 62.0, BOARD_T, smd_black, "Q1_S8050"))
solids.append(colored_box(2.0, 1.25, 0.8, 16.5, 49.5, BOARD_T, Color(0.15, 0.80, 0.25), "D3_LED_Green"))
solids.append(colored_box(2.0, 1.25, 0.8, 35.5, 58.8, BOARD_T, Color(0.88, 0.18, 0.18), "D5_LED_Red"))

for ref, kx, ky, rot in [
    ("R1", 10.5, 22.8, 0), ("R2", 10.5, 28.8, 0), ("R3", 16.5, 46.5, 0),
    ("R4", 38.0, 17.8, 0), ("R5", 64.5, 12.2, 0), ("R6", 68.5, 56.2, 0),
    ("R7", 30.0, 55.2, 0), ("R8", 26.2, 57.5, 90), ("R9", 35.5, 55.2, 0),
]:
    solids.append(colored_box(2.0, 1.25, 0.55, kx, ky, BOARD_T, smd_black, f"{ref}_0805", rot_z=rot))

for ref, kx, ky, rot in [
    ("C2", 26.0, 20.5, 0), ("C3", 20.0, 52.8, 90), ("C4", 24.0, 53.6, 0),
    ("C5", 24.5, 12.2, 0), ("C6", 76.8, 59.5, 90),
]:
    solids.append(colored_box(2.0, 1.25, 0.85, kx, ky, BOARD_T, smd_tan, f"{ref}_0805", rot_z=rot))

part = Compound(children=solids, label="SmartDoor_PCB_Assembly")
