"""Generate the complete KiCad 8 SmartDoor Carrier PCB project.

Outputs under pcb/:
  - smartdoor.kicad_pro  (KiCad 8 project + JLCPCB 2-layer netclass rules)
  - smartdoor.kicad_sch  (Orthogonally wired KiCad 8 schematic)
  - smartdoor.kicad_pcb  (Routed 2-layer 90x70 mm PCB with 45-deg traces, GND plane & RF keepout)
  - bom.csv              (JLCPCB-ready Bill of Materials with LCSC part numbers)
  - cpl.csv              (Pick-and-place centroid file)
"""

from __future__ import annotations

import csv
import json
import math
import uuid
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable

PCB_DIR = Path(__file__).resolve().parent.parent
BOARD_W = 90.0
BOARD_H = 70.0
CORNER_R = 2.0

# Deterministic UUID generator so regenerating produces clean diffs
_UUID_NS = uuid.UUID("7a4e6b10-5c8c-4c32-9b81-2f4c8f6e1a01")
_uuid_counter = 0


def next_uuid(tag: str = "") -> str:
    global _uuid_counter
    _uuid_counter += 1
    return str(uuid.uuid5(_UUID_NS, f"{_uuid_counter}:{tag}"))


def fnum(v: float) -> str:
    s = f"{v:.4f}".rstrip("0").rstrip(".")
    return "0" if s == "-0" else s


# ---------------------------------------------------------------------------
# Net table (single source of truth shared between schematic and PCB)
# ---------------------------------------------------------------------------

NET_NAMES = [
    "",              # 0 (unconnected)
    "GND",           # 1
    "+5V",           # 2
    "+3V3",          # 3
    "VBUS_IN",       # 4
    "VEXT_5V",       # 5
    "V5_OR",         # 6
    "USB_CC1",       # 7
    "USB_CC2",       # 8
    "PWR_LED_A",     # 9
    "LCD_V0",        # 10
    "LCD_RS",        # 11
    "LCD_E",         # 12
    "LCD_D4",        # 13
    "LCD_D5",        # 14
    "LCD_D6",        # 15
    "LCD_D7",        # 16
    "LCD_BLA",       # 17
    "BUZZER_CTRL",   # 18
    "BZ_BASE",       # 19
    "BZ_MINUS",      # 20
    "LOCK_CTRL",     # 21
    "LOCK_LED_A",    # 22
    "BOOT_BTN",      # 23
    "HALL_DO",       # 24
]
NET_ID = {name: i for i, name in enumerate(NET_NAMES)}


# ---------------------------------------------------------------------------
# PCB Footprint Primitives
# ---------------------------------------------------------------------------

@dataclass
class PadSpec:
    num: str
    pad_type: str      # "smd" | "thru_hole" | "np_thru_hole"
    shape: str         # "rect" | "roundrect" | "circle" | "oval"
    x: float           # local pad X (mm)
    y: float           # local pad Y (mm)
    w: float           # pad width (mm)
    h: float           # pad height (mm)
    drill: float = 0.0
    layers: str = '"F.Cu" "F.Paste" "F.Mask"'
    net: str = ""


@dataclass
class FootprintSpec:
    ref: str
    value: str
    lib_id: str
    x: float
    y: float
    rot: float = 0.0
    pads: list[PadSpec] = field(default_factory=list)
    silk_rect: tuple[float, float, float, float] | None = None  # local (x1, y1, x2, y2)
    courtyard: tuple[float, float, float, float] | None = None
    silk_circle: tuple[float, float, float] | None = None       # local (cx, cy, r)
    silk_note: str = ""
    ref_offset: tuple[float, float] = (0.0, -2.2)
    val_offset: tuple[float, float] = (0.0, 2.2)
    # BOM metadata
    description: str = ""
    package: str = ""
    lcsc: str = ""
    include_bom: bool = True

    def world_pad(self, pad_num: str) -> tuple[float, float]:
        for p in self.pads:
            if p.num == pad_num:
                rad = math.radians(-self.rot)  # KiCad positive rotation is CCW on screen (+Y down)
                wx = self.x + p.x * math.cos(rad) - p.y * math.sin(rad)
                wy = self.y + p.x * math.sin(rad) + p.y * math.cos(rad)
                return (round(wx, 4), round(wy, 4))
        raise KeyError(f"Pad {pad_num} not found on {self.ref}")


def make_0805(
    ref: str,
    value: str,
    x: float,
    y: float,
    net1: str,
    net2: str,
    rot: float = 0.0,
    lib_id: str = "Resistor_SMD:R_0805_2012Metric",
    description: str = "",
    lcsc: str = "",
    ref_offset: tuple[float, float] = (0.0, -1.8),
) -> FootprintSpec:
    return FootprintSpec(
        ref=ref,
        value=value,
        lib_id=lib_id,
        x=x,
        y=y,
        rot=rot,
        pads=[
            PadSpec("1", "smd", "roundrect", -1.0, 0.0, 1.0, 1.3, net=net1),
            PadSpec("2", "smd", "roundrect", 1.0, 0.0, 1.0, 1.3, net=net2),
        ],
        silk_rect=(-1.6, -0.85, 1.6, 0.85),
        courtyard=(-1.7, -0.95, 1.7, 0.95),
        ref_offset=ref_offset,
        val_offset=(0.0, 1.9),
        description=description,
        package="0805",
        lcsc=lcsc,
    )


def make_1206(
    ref: str,
    value: str,
    x: float,
    y: float,
    net1: str,
    net2: str,
    rot: float = 0.0,
    lib_id: str = "Fuse:Fuse_1206_3216Metric",
    description: str = "",
    lcsc: str = "",
) -> FootprintSpec:
    return FootprintSpec(
        ref=ref,
        value=value,
        lib_id=lib_id,
        x=x,
        y=y,
        rot=rot,
        pads=[
            PadSpec("1", "smd", "roundrect", -1.5, 0.0, 1.15, 1.75, net=net1),
            PadSpec("2", "smd", "roundrect", 1.5, 0.0, 1.15, 1.75, net=net2),
        ],
        silk_rect=(-2.2, -1.05, 2.2, 1.05),
        courtyard=(-2.35, -1.15, 2.35, 1.15),
        ref_offset=(-2.8, 0.0),
        val_offset=(2.8, 0.0),
        description=description,
        package="1206",
        lcsc=lcsc,
    )


def make_sma_diode(
    ref: str,
    value: str,
    x: float,
    y: float,
    net_k: str,
    net_a: str,
    rot: float = 0.0,
    description: str = "Schottky Diode 40V 3A SMA",
    lcsc: str = "C8678",
) -> FootprintSpec:
    # Pin 1 = Cathode (-X), Pin 2 = Anode (+X) -> rot=180 puts Anode on -X, Cathode on +X
    return FootprintSpec(
        ref=ref,
        value=value,
        lib_id="Diode_SMD:D_SMA",
        x=x,
        y=y,
        rot=rot,
        pads=[
            PadSpec("1", "smd", "roundrect", -2.0, 0.0, 1.7, 1.8, net=net_k),
            PadSpec("2", "smd", "roundrect", 2.0, 0.0, 1.7, 1.8, net=net_a),
        ],
        silk_rect=(-3.0, -1.5, 3.0, 1.5),
        courtyard=(-3.15, -1.65, 3.15, 1.65),
        ref_offset=(0.0, -2.3),
        val_offset=(0.0, 2.3),
        description=description,
        package="SMA (DO-214AC)",
        lcsc=lcsc,
    )


def make_sod123_diode(
    ref: str,
    value: str,
    x: float,
    y: float,
    net_k: str,
    net_a: str,
    rot: float = 0.0,
    description: str = "Fast Switching Diode 100V SOD-123",
    lcsc: str = "C2099",
) -> FootprintSpec:
    return FootprintSpec(
        ref=ref,
        value=value,
        lib_id="Diode_SMD:D_SOD-123",
        x=x,
        y=y,
        rot=rot,
        pads=[
            PadSpec("1", "smd", "roundrect", -1.65, 0.0, 0.95, 1.2, net=net_k),
            PadSpec("2", "smd", "roundrect", 1.65, 0.0, 0.95, 1.2, net=net_a),
        ],
        silk_rect=(-2.25, -0.95, 2.25, 0.95),
        courtyard=(-2.35, -1.05, 2.35, 1.05),
        ref_offset=(-2.6, 0.0),
        val_offset=(2.6, 0.0),
        description=description,
        package="SOD-123",
        lcsc=lcsc,
    )


def make_sot23_npn(
    ref: str,
    value: str,
    x: float,
    y: float,
    net_b: str,
    net_e: str,
    net_c: str,
    rot: float = 0.0,
) -> FootprintSpec:
    # Standard SOT-23: Pin 1 (B) top-left, Pin 2 (E) bottom-left, Pin 3 (C) middle-right
    return FootprintSpec(
        ref=ref,
        value=value,
        lib_id="Package_TO_SOT_SMD:SOT-23",
        x=x,
        y=y,
        rot=rot,
        pads=[
            PadSpec("1", "smd", "roundrect", -1.1, -0.95, 1.1, 0.6, net=net_b),
            PadSpec("2", "smd", "roundrect", -1.1, 0.95, 1.1, 0.6, net=net_e),
            PadSpec("3", "smd", "roundrect", 1.1, 0.0, 1.1, 0.6, net=net_c),
        ],
        silk_rect=(-1.8, -1.6, 1.8, 1.6),
        courtyard=(-1.95, -1.75, 1.95, 1.75),
        ref_offset=(0.0, -2.5),
        val_offset=(0.0, 2.5),
        description="NPN Transistor 40V 500mA SOT-23 (Buzzer Driver)",
        package="SOT-23",
        lcsc="C2146",
    )


def make_esp32_devkit_30pin(x_pin15: float, y_top_row: float) -> FootprintSpec:
    """DOIT ESP32 DevKit V1 30-pin socket, oriented horizontally:
    - Top row (y=0 local, left->right): pins 15 (VIN) down to 1 (EN)
    - Bottom row (y=+25.4 local, left->right): pins 16 (3V3) up to 30 (IO23)
    - USB connector at left (-X), WiFi antenna at right (+X).
    """
    top_nets = {
        "15": "+5V",
        "14": "GND",
        "13": "LCD_RS",
        "12": "LCD_E",
        "11": "LCD_D4",
        "10": "LCD_D5",
        "9": "LCD_D6",
        "8": "LCD_D7",
    }
    bot_nets = {
        "16": "+3V3",
        "17": "BUZZER_CTRL",
        "18": "LOCK_CTRL",
        "19": "BOOT_BTN",
        "20": "HALL_DO",
    }
    pads: list[PadSpec] = []
    # Top row: col 0..14 corresponds to pin 15..1
    for col in range(15):
        pin = str(15 - col)
        shape = "rect" if pin == "1" else "circle"
        pads.append(
            PadSpec(
                num=pin,
                pad_type="thru_hole",
                shape=shape,
                x=round(col * 2.54, 4),
                y=0.0,
                w=1.7,
                h=1.7,
                drill=1.0,
                layers='"*.Cu" "*.Mask"',
                net=top_nets.get(pin, ""),
            )
        )
    # Bottom row: col 0..14 corresponds to pin 16..30
    for col in range(15):
        pin = str(16 + col)
        pads.append(
            PadSpec(
                num=pin,
                pad_type="thru_hole",
                shape="circle",
                x=round(col * 2.54, 4),
                y=25.4,
                w=1.7,
                h=1.7,
                drill=1.0,
                layers='"*.Cu" "*.Mask"',
                net=bot_nets.get(pin, ""),
            )
        )
    # DevKit V1 physical envelope: 51.5 mm long x 28.0 mm wide
    # USB overhang left: -6.5 mm; WiFi antenna overhang right: +9.4 mm beyond pin 1 (35.56+9.44=45.0)
    return FootprintSpec(
        ref="U1",
        value="ESP32-DevKit-V1-30P",
        lib_id="RF_Module:ESP32_DevKit_V1_30Pin",
        x=x_pin15,
        y=y_top_row,
        rot=0.0,
        pads=pads,
        silk_rect=(-6.0, -1.4, 44.5, 26.8),
        courtyard=(-6.2, -1.6, 44.7, 27.0),
        silk_note="ESP32 DEVKIT V1 (USB LEFT / WIFI ANT RIGHT)",
        ref_offset=(18.0, 11.0),
        val_offset=(18.0, 14.5),
        description="ESP32 DevKit V1 30-Pin Dual 1x15 Female Header Socket (25.4mm row spacing)",
        package="2x15 Pin Socket 2.54mm",
        lcsc="C2337",
    )


def make_pin_header_1xn(
    ref: str,
    value: str,
    n: int,
    x1: float,
    y1: float,
    pin_nets: dict[str, str],
    pitch: float = 2.54,
    rot: float = 0.0,
    lib_id: str | None = None,
    description: str = "",
    lcsc: str = "",
    ref_offset: tuple[float, float] = (0.0, -2.6),
) -> FootprintSpec:
    pads: list[PadSpec] = []
    for i in range(1, n + 1):
        p = str(i)
        pads.append(
            PadSpec(
                num=p,
                pad_type="thru_hole",
                shape="rect" if i == 1 else "circle",
                x=round((i - 1) * pitch, 4),
                y=0.0,
                w=1.7,
                h=1.7,
                drill=1.0,
                layers='"*.Cu" "*.Mask"',
                net=pin_nets.get(p, ""),
            )
        )
    span = (n - 1) * pitch
    return FootprintSpec(
        ref=ref,
        value=value,
        lib_id=lib_id or f"Connector_PinHeader_2.54mm:PinHeader_1x{n:02d}_P2.54mm_Vertical",
        x=x1,
        y=y1,
        rot=rot,
        pads=pads,
        silk_rect=(-1.35, -1.35, span + 1.35, 1.35),
        courtyard=(-1.5, -1.5, span + 1.5, 1.5),
        ref_offset=ref_offset,
        val_offset=(span / 2.0, 2.6),
        description=description,
        package=f"1x{n} Header {pitch:.2f}mm",
        lcsc=lcsc,
    )


def make_usbc_power_6p(x: float, y: float) -> FootprintSpec:
    """USB-C 6-pin Power-only Receptacle (TYPE-C-31-M-17 / HRO) facing left board edge."""
    # Pads sit along X = +2.5 mm from front edge; 2 mounting shield tabs at Y=±4.32
    pads = [
        PadSpec("A1", "smd", "roundrect", 2.2, -3.2, 1.6, 0.7, net="GND"),
        PadSpec("A4", "smd", "roundrect", 2.2, -2.0, 1.6, 0.7, net="VBUS_IN"),
        PadSpec("A5", "smd", "roundrect", 2.2, -0.7, 1.6, 0.55, net="USB_CC1"),
        PadSpec("B5", "smd", "roundrect", 2.2, 0.7, 1.6, 0.55, net="USB_CC2"),
        PadSpec("B4", "smd", "roundrect", 2.2, 2.0, 1.6, 0.7, net="VBUS_IN"),
        PadSpec("B1", "smd", "roundrect", 2.2, 3.2, 1.6, 0.7, net="GND"),
        PadSpec("S1", "thru_hole", "oval", -1.2, -4.32, 1.4, 2.0, drill=0.8, layers='"*.Cu" "*.Mask"', net="GND"),
        PadSpec("S2", "thru_hole", "oval", -1.2, 4.32, 1.4, 2.0, drill=0.8, layers='"*.Cu" "*.Mask"', net="GND"),
    ]
    return FootprintSpec(
        ref="J4",
        value="USB-C_5V_Power",
        lib_id="Connector_USB:USB_C_Receptacle_HRO_TYPE-C-31-M-17",
        x=x,
        y=y,
        rot=0.0,
        pads=pads,
        silk_rect=(-3.5, -4.6, 3.2, 4.6),
        courtyard=(-3.8, -5.0, 3.4, 5.0),
        ref_offset=(0.0, -5.8),
        val_offset=(0.0, 5.8),
        description="USB-C 6-Pin Power-Only Receptacle (5V Input)",
        package="USB-C 6P SMD",
        lcsc="C2765186",
    )


def make_screw_terminal_2p(x: float, y: float) -> FootprintSpec:
    """2-pin 5.08 mm pitch screw terminal (vertical pins along Y)."""
    pads = [
        PadSpec("1", "thru_hole", "rect", 0.0, -2.54, 2.6, 2.6, drill=1.3, layers='"*.Cu" "*.Mask"', net="VEXT_5V"),
        PadSpec("2", "thru_hole", "circle", 0.0, 2.54, 2.6, 2.6, drill=1.3, layers='"*.Cu" "*.Mask"', net="GND"),
    ]
    return FootprintSpec(
        ref="J5",
        value="5V_DC_IN",
        lib_id="TerminalBlock_Phoenix:TerminalBlock_Phoenix_MKDS-1,5-2-5.08_1x02_P5.08mm_Horizontal",
        x=x,
        y=y,
        rot=0.0,
        pads=pads,
        silk_rect=(-3.8, -5.08, 3.8, 5.08),
        courtyard=(-4.0, -5.3, 4.0, 5.3),
        ref_offset=(0.0, -6.2),
        val_offset=(0.0, 6.2),
        description="2-Pin 5.08mm Screw Terminal Block (External 5V DC Input)",
        package="TB 2P 5.08mm",
        lcsc="C8465",
    )


def make_trimpot_3362p(x: float, y: float) -> FootprintSpec:
    """Bourns 3362P 10k contrast trimmer potentiometer."""
    pads = [
        PadSpec("1", "thru_hole", "rect", -2.54, 0.0, 1.7, 1.7, drill=0.9, layers='"*.Cu" "*.Mask"', net="+5V"),
        PadSpec("2", "thru_hole", "circle", 0.0, 2.54, 1.7, 1.7, drill=0.9, layers='"*.Cu" "*.Mask"', net="LCD_V0"),
        PadSpec("3", "thru_hole", "circle", 2.54, 0.0, 1.7, 1.7, drill=0.9, layers='"*.Cu" "*.Mask"', net="GND"),
    ]
    return FootprintSpec(
        ref="RV1",
        value="10k",
        lib_id="Potentiometer_THT:Potentiometer_Bourns_3362P_Vertical",
        x=x,
        y=y,
        rot=0.0,
        pads=pads,
        silk_rect=(-3.5, -2.5, 3.5, 4.5),
        courtyard=(-3.8, -2.8, 3.8, 4.8),
        ref_offset=(0.0, -3.5),
        val_offset=(0.0, 5.6),
        description="10k Trimmer Potentiometer 3362P (LCD1602 Contrast V0)",
        package="3362P THT",
        lcsc="C118952",
    )


def make_electrolytic_cap(x: float, y: float) -> FootprintSpec:
    """100uF 16V Radial Electrolytic Capacitor, D6.3mm P2.5mm."""
    pads = [
        PadSpec("1", "thru_hole", "rect", -1.25, 0.0, 1.8, 1.8, drill=0.8, layers='"*.Cu" "*.Mask"', net="+5V"),
        PadSpec("2", "thru_hole", "circle", 1.25, 0.0, 1.8, 1.8, drill=0.8, layers='"*.Cu" "*.Mask"', net="GND"),
    ]
    return FootprintSpec(
        ref="C1",
        value="100uF/16V",
        lib_id="Capacitor_THT:CP_Radial_D6.3mm_P2.50mm",
        x=x,
        y=y,
        rot=0.0,
        pads=pads,
        silk_circle=(0.0, 0.0, 3.3),
        courtyard=(-3.5, -3.5, 3.5, 3.5),
        ref_offset=(0.0, -4.3),
        val_offset=(0.0, 4.3),
        description="100uF 16V Radial Electrolytic Bulk Capacitor (+5V Rail)",
        package="Radial D6.3mm",
        lcsc="C1765",
    )


def make_buzzer_12mm(x: float, y: float) -> FootprintSpec:
    """12mm 5V Active Buzzer, 7.6mm pin spacing."""
    pads = [
        PadSpec("1", "thru_hole", "rect", -3.8, 0.0, 1.9, 1.9, drill=0.9, layers='"*.Cu" "*.Mask"', net="+5V"),
        PadSpec("2", "thru_hole", "circle", 3.8, 0.0, 1.9, 1.9, drill=0.9, layers='"*.Cu" "*.Mask"', net="BZ_MINUS"),
    ]
    return FootprintSpec(
        ref="BZ1",
        value="ActiveBuzzer_5V",
        lib_id="Buzzer_Beeper:Buzzer_12x9.5RM7.6",
        x=x,
        y=y,
        rot=0.0,
        pads=pads,
        silk_circle=(0.0, 0.0, 6.0),
        courtyard=(-6.2, -6.2, 6.2, 6.2),
        ref_offset=(0.0, -7.0),
        val_offset=(0.0, 7.0),
        description="5V Active Buzzer 12mmx9.5mm 7.6mm Pitch",
        package="D12mm THT",
        lcsc="C95297",
    )


def make_tactile_switch(x: float, y: float) -> FootprintSpec:
    """6x6mm THT Tactile Push Button (4-pin, internally paired 1-2 and 3-4)."""
    pads = [
        PadSpec("1", "thru_hole", "circle", -3.25, -2.25, 1.8, 1.8, drill=1.0, layers='"*.Cu" "*.Mask"', net="BOOT_BTN"),
        PadSpec("2", "thru_hole", "circle", -3.25, 2.25, 1.8, 1.8, drill=1.0, layers='"*.Cu" "*.Mask"', net="BOOT_BTN"),
        PadSpec("3", "thru_hole", "circle", 3.25, -2.25, 1.8, 1.8, drill=1.0, layers='"*.Cu" "*.Mask"', net="GND"),
        PadSpec("4", "thru_hole", "circle", 3.25, 2.25, 1.8, 1.8, drill=1.0, layers='"*.Cu" "*.Mask"', net="GND"),
    ]
    return FootprintSpec(
        ref="SW1",
        value="SETUP_BOOT",
        lib_id="Button_Switch_THT:SW_PUSH_6mm",
        x=x,
        y=y,
        rot=0.0,
        pads=pads,
        silk_rect=(-3.1, -3.1, 3.1, 3.1),
        courtyard=(-4.3, -3.3, 4.3, 3.3),
        ref_offset=(0.0, -4.1),
        val_offset=(0.0, 4.1),
        description="6x6mm Tactile Switch (Hold 3s on Boot for WiFi Setup)",
        package="Tactile 6x6mm THT",
        lcsc="C318884",
    )


def make_jst_xh_3p(x_pin1: float, y: float) -> FootprintSpec:
    """JST-XH 3-pin 2.50mm vertical shrouded header for off-board Hall A3144 sensor."""
    pads = [
        PadSpec("1", "thru_hole", "rect", 0.0, 0.0, 1.75, 1.75, drill=0.95, layers='"*.Cu" "*.Mask"', net="+3V3"),
        PadSpec("2", "thru_hole", "circle", 2.50, 0.0, 1.75, 1.75, drill=0.95, layers='"*.Cu" "*.Mask"', net="GND"),
        PadSpec("3", "thru_hole", "circle", 5.00, 0.0, 1.75, 1.75, drill=0.95, layers='"*.Cu" "*.Mask"', net="HALL_DO"),
    ]
    return FootprintSpec(
        ref="J6",
        value="HALL_A3144",
        lib_id="Connector_JST:JST_XH_B3B-XH-A_1x03_P2.50mm_Vertical",
        x=x_pin1,
        y=y,
        rot=0.0,
        pads=pads,
        silk_rect=(-2.45, -2.35, 7.45, 3.4),
        courtyard=(-2.7, -2.6, 7.7, 3.65),
        ref_offset=(2.5, -3.5),
        val_offset=(2.5, 4.4),
        description="JST-XH 3-Pin 2.50mm Connector (Off-board Hall Sensor A3144)",
        package="JST-XH 3P",
        lcsc="C158012",
    )


def make_mounting_hole(ref: str, x: float, y: float) -> FootprintSpec:
    return FootprintSpec(
        ref=ref,
        value="M3",
        lib_id="MountingHole:MountingHole_3.2mm_M3",
        x=x,
        y=y,
        rot=0.0,
        pads=[
            PadSpec("1", "np_thru_hole", "circle", 0.0, 0.0, 3.2, 3.2, drill=3.2, layers='"*.Cu" "*.Mask"', net="")
        ],
        silk_circle=(0.0, 0.0, 2.8),
        courtyard=(-3.0, -3.0, 3.0, 3.0),
        ref_offset=(0.0, -3.6),
        val_offset=(0.0, 3.6),
        include_bom=False,
    )


# ---------------------------------------------------------------------------
# Assemble all SmartDoor footprints with verified coordinates
# ---------------------------------------------------------------------------

def build_footprints() -> list[FootprintSpec]:
    fps: list[FootprintSpec] = []

    # 4 corner M3 mounting holes
    fps.append(make_mounting_hole("H1", 4.5, 4.5))
    fps.append(make_mounting_hole("H2", 85.5, 4.5))
    fps.append(make_mounting_hole("H3", 4.5, 65.5))
    fps.append(make_mounting_hole("H4", 85.5, 65.5))

    # ESP32 DevKit V1 30-pin carrier socket (USB left, WiFi antenna right)
    fps.append(make_esp32_devkit_30pin(28.0, 25.0))

    # LCD 1602 1x16 vertical header along top edge
    fps.append(
        make_pin_header_1xn(
            ref="J1",
            value="LCD1602_16P",
            n=16,
            x1=25.0,
            y1=7.5,
            pin_nets={
                "1": "GND",
                "2": "+5V",
                "3": "LCD_V0",
                "4": "LCD_RS",
                "5": "GND",
                "6": "LCD_E",
                "11": "LCD_D4",
                "12": "LCD_D5",
                "13": "LCD_D6",
                "14": "LCD_D7",
                "15": "LCD_BLA",
                "16": "GND",
            },
            description="1x16 2.54mm Female Header (LCD 1602 4-bit Parallel)",
            lcsc="C5116535",
            ref_offset=(19.0, -2.8),
        )
    )

    # Contrast trimmer pot, LCD decoupling cap, LCD backlight resistor, GPIO12 pull-down
    fps.append(make_trimpot_3362p(15.5, 10.5))
    fps.append(
        make_0805(
            "C5", "100nF", 24.5, 12.2, "GND", "+5V", rot=0.0,
            lib_id="Capacitor_SMD:C_0805_2012Metric",
            description="100nF 50V X7R Ceramic Cap (LCD VDD Decoupling)", lcsc="C49678",
        )
    )
    fps.append(
        make_0805(
            "R5", "100R", 64.5, 12.2, "LCD_BLA", "+5V", rot=0.0,
            description="100 Ohm 1% 0805 Resistor (LCD Backlight Current Limit)", lcsc="C17408",
        )
    )
    fps.append(
        make_0805(
            "R4", "10k", 38.0, 17.8, "LCD_E", "GND", rot=0.0,
            description="10k 1% 0805 Pull-Down (ESP32 GPIO12/MTDI Boot Strapping Safety)", lcsc="C17414",
        )
    )

    # Power input & conditioning (left edge)
    fps.append(make_usbc_power_6p(4.0, 26.0))
    fps.append(
        make_0805(
            "R1", "5.1k", 10.5, 22.8, "USB_CC1", "GND", rot=0.0,
            description="5.1k 1% 0805 USB-C CC1 Pull-Down Resistor", lcsc="C27834",
        )
    )
    fps.append(
        make_0805(
            "R2", "5.1k", 10.5, 28.8, "USB_CC2", "GND", rot=0.0,
            description="5.1k 1% 0805 USB-C CC2 Pull-Down Resistor", lcsc="C27834",
        )
    )
    fps.append(make_sma_diode("D1", "SS34", 13.5, 33.0, net_k="V5_OR", net_a="VBUS_IN", rot=180.0))
    fps.append(make_screw_terminal_2p(6.5, 44.5))
    fps.append(make_sma_diode("D2", "SS34", 14.5, 39.5, net_k="V5_OR", net_a="VEXT_5V", rot=180.0))
    fps.append(
        make_1206(
            "F1", "1A_PTC", 19.5, 36.2, "V5_OR", "+5V", rot=90.0,
            description="1.0A 16V Resettable PTC Polyfuse 1206 (+5V Rail)", lcsc="C369156",
        )
    )
    fps.append(make_electrolytic_cap(19.5, 19.5))
    fps.append(
        make_0805(
            "C2", "100nF", 26.0, 20.5, "+5V", "GND", rot=0.0,
            lib_id="Capacitor_SMD:C_0805_2012Metric",
            description="100nF 50V X7R Ceramic Cap (ESP32 VIN Decoupling)", lcsc="C49678",
        )
    )
    fps.append(
        make_0805(
            "C3", "10uF", 20.0, 52.8, "+3V3", "GND", rot=90.0,
            lib_id="Capacitor_SMD:C_0805_2012Metric",
            description="10uF 16V X5R Ceramic Cap (3.3V Rail Bulk)", lcsc="C15850",
        )
    )
    fps.append(
        make_0805(
            "C4", "100nF", 24.0, 53.6, "+3V3", "GND", rot=0.0,
            lib_id="Capacitor_SMD:C_0805_2012Metric",
            description="100nF 50V X7R Ceramic Cap (3.3V Rail Decoupling)", lcsc="C49678",
        )
    )
    fps.append(
        make_0805(
            "R3", "1k", 16.5, 46.5, "+3V3", "PWR_LED_A", rot=180.0,
            description="1k 1% 0805 Power LED Current-Limit Resistor", lcsc="C17513",
        )
    )
    fps.append(
        make_0805(
            "D3", "LED_Green", 16.5, 49.5, "GND", "PWR_LED_A", rot=180.0,
            lib_id="LED_SMD:LED_0805_2012Metric",
            description="Green 0805 Power Indicator LED (+3V3)", lcsc="C2297",
        )
    )

    # Bottom Zone: Active Buzzer + NPN driver stage
    fps.append(make_buzzer_12mm(15.0, 61.0))
    fps.append(make_sod123_diode("D4", "1N4148W", 23.0, 61.0, net_k="+5V", net_a="BZ_MINUS", rot=90.0))
    fps.append(
        make_0805(
            "R7", "1k", 30.0, 55.2, "BUZZER_CTRL", "BZ_BASE", rot=180.0,
            description="1k 1% 0805 Buzzer NPN Base Resistor (GPIO15)", lcsc="C17513",
        )
    )
    fps.append(
        make_0805(
            "R8", "10k", 26.2, 57.5, "BZ_BASE", "GND", rot=90.0,
            description="10k 1% 0805 Buzzer NPN Base Pull-Down (Silent at Boot)", lcsc="C17414",
        )
    )
    fps.append(make_sot23_npn("Q1", "S8050", 28.2, 62.0, net_b="BZ_BASE", net_e="GND", net_c="BZ_MINUS", rot=180.0))

    # Lock LED + Relay/Servo 3-pin Header on GPIO2
    fps.append(
        make_0805(
            "R9", "220R", 35.5, 55.2, "LOCK_CTRL", "LOCK_LED_A", rot=0.0,
            description="220 Ohm 1% 0805 Lock Indicator LED Resistor (GPIO2)", lcsc="C17557",
        )
    )
    fps.append(
        make_0805(
            "D5", "LED_Red", 35.5, 58.8, "GND", "LOCK_LED_A", rot=0.0,
            lib_id="LED_SMD:LED_0805_2012Metric",
            description="Red 0805 Lock Actuator Indicator LED", lcsc="C84256",
        )
    )
    fps.append(
        make_pin_header_1xn(
            ref="J7",
            value="RELAY_SERVO",
            n=3,
            x1=39.5,
            y1=64.0,
            pin_nets={"1": "LOCK_CTRL", "2": "+5V", "3": "GND"},
            description="1x3 2.54mm Header (GPIO2 Signal / +5V / GND for Relay or Servo)",
            lcsc="C492401",
            ref_offset=(2.54, -2.5),
        )
    )

    # External Setup / BOOT button on GPIO0
    fps.append(make_tactile_switch(54.0, 61.5))

    # Hall A3144 JST-XH 3-pin connector + pull-up + EMI filter cap
    fps.append(make_jst_xh_3p(67.0, 62.5))
    fps.append(
        make_0805(
            "R6", "10k", 68.5, 56.2, "+3V3", "HALL_DO", rot=0.0,
            description="10k 1% 0805 External Pull-Up for Hall Sensor A3144 (GPIO4)", lcsc="C17414",
        )
    )
    fps.append(
        make_0805(
            "C6", "10nF", 76.8, 59.5, "HALL_DO", "GND", rot=90.0,
            lib_id="Capacitor_SMD:C_0805_2012Metric",
            description="10nF 50V X7R EMI Filter Cap on Hall Sensor Input", lcsc="C1710",
        )
    )

    return fps


# ---------------------------------------------------------------------------
# Clean Octilinear Trace Routing & Vias
# ---------------------------------------------------------------------------

@dataclass
class SegmentSpec:
    x1: float
    y1: float
    x2: float
    y2: float
    width: float
    layer: str  # "F.Cu" | "B.Cu"
    net: str


@dataclass
class ViaSpec:
    x: float
    y: float
    net: str
    size: float = 0.8
    drill: float = 0.4


def add_poly(
    segs: list[SegmentSpec],
    pts: list[tuple[float, float]],
    width: float,
    layer: str,
    net: str,
) -> None:
    """Appends non-zero-length copper segments along an octilinear polyline."""
    for (x1, y1), (x2, y2) in zip(pts, pts[1:]):
        if math.hypot(x2 - x1, y2 - y1) > 1e-4:
            segs.append(SegmentSpec(round(x1, 4), round(y1, 4), round(x2, 4), round(y2, 4), width, layer, net))


def build_routing(fp_map: dict[str, FootprintSpec]) -> tuple[list[SegmentSpec], list[ViaSpec]]:
    segs: list[SegmentSpec] = []
    vias: list[ViaSpec] = []

    def p(ref: str, pin: str) -> tuple[float, float]:
        return fp_map[ref].world_pad(pin)

    W_SIG = 0.30
    W_PWR = 0.80
    W_DRV = 0.50

    # --- 1. USB-C CC1 / CC2 pull-downs ---
    # J4.A5 -> R1.1, J4.B5 -> R2.1
    j4_a5 = p("J4", "A5")
    r1_1 = p("R1", "1")
    add_poly(segs, [j4_a5, (8.0, j4_a5[1]), (9.5, r1_1[1]), r1_1], W_SIG, "F.Cu", "USB_CC1")

    j4_b5 = p("J4", "B5")
    r2_1 = p("R2", "1")
    add_poly(segs, [j4_b5, (8.0, j4_b5[1]), (9.5, r2_1[1]), r2_1], W_SIG, "F.Cu", "USB_CC2")

    # --- 2. USB-C VBUS_IN -> D1.2 (Anode) ---
    j4_a4 = p("J4", "A4")
    j4_b4 = p("J4", "B4")
    d1_a = p("D1", "2")  # rot=180 -> Anode at (11.5, 33.0), Cathode at (15.5, 33.0)
    # Join J4.A4 and J4.B4 via B.Cu under CC1/CC2 so zero crossing on F.Cu
    vias.append(ViaSpec(7.6, j4_a4[1], "VBUS_IN", size=0.9, drill=0.45))
    vias.append(ViaSpec(7.6, j4_b4[1], "VBUS_IN", size=0.9, drill=0.45))
    add_poly(segs, [j4_a4, (7.6, j4_a4[1])], W_PWR, "F.Cu", "VBUS_IN")
    add_poly(segs, [j4_b4, (7.6, j4_b4[1])], W_PWR, "F.Cu", "VBUS_IN")
    add_poly(segs, [(7.6, j4_a4[1]), (7.6, j4_b4[1])], W_PWR, "B.Cu", "VBUS_IN")
    # Route from (7.6, j4_b4[1]) on F.Cu down to D1.A (11.5, 33.0)
    add_poly(segs, [(7.6, j4_b4[1]), (7.6, 31.0), (9.6, 33.0), d1_a], W_PWR, "F.Cu", "VBUS_IN")

    # --- 3. External 5V Terminal J5.1 -> D2.2 (Anode) ---
    j5_1 = p("J5", "1")
    d2_a = p("D2", "2")  # (12.5, 39.5)
    add_poly(segs, [j5_1, (10.0, j5_1[1]), (12.5, d2_a[1]), d2_a], W_PWR, "F.Cu", "VEXT_5V")

    # --- 4. Power OR-ing: D1.K + D2.K -> F1.1 ---
    d1_k = p("D1", "1")  # (15.5, 33.0)
    d2_k = p("D2", "1")  # (16.5, 39.5)
    f1_1 = p("F1", "1")  # rot=90: pad 1 (-1.5,0) -> (19.5, 37.7), pad 2 -> (19.5, 34.7)
    add_poly(segs, [d1_k, (16.8, d1_k[1]), (16.8, 37.7), f1_1], W_PWR, "F.Cu", "V5_OR")
    add_poly(segs, [d2_k, (16.8, d2_k[1]), (16.8, 37.7)], W_PWR, "F.Cu", "V5_OR")

    # --- 5. Main +5V Power Rail (0.80 mm wide) ---
    # Nodes: F1.2 (19.5, 34.7), C1.1 (18.25, 19.5), C2.1 (25.0, 20.5), U1.15 (28.0, 25.0),
    #        RV1.1 (12.96, 10.5), C5.2 (25.5, 12.2), J1.2 (27.54, 7.5), R5.2 (65.5, 12.2),
    #        BZ1.1 (11.2, 61.0), D4.1 (23.0, 62.65), J7.2 (42.04, 64.0)
    f1_2 = p("F1", "2")
    c1_1 = p("C1", "1")
    c2_1 = p("C2", "1")
    u1_vin = p("U1", "15")
    rv1_1 = p("RV1", "1")
    c5_2 = p("C5", "2")
    j1_2 = p("J1", "2")
    r5_2 = p("R5", "2")
    bz1_1 = p("BZ1", "1")
    d4_k = p("D4", "1")
    j7_2 = p("J7", "2")

    # F1.2 -> C1.1 -> C2.1 -> U1.15 (all clean F.Cu!)
    add_poly(segs, [f1_2, (19.5, 29.0), (18.25, 27.75), c1_1], W_PWR, "F.Cu", "+5V")
    add_poly(segs, [c1_1, (18.25, 15.8), (22.5, 15.8), (25.0, 18.3), c2_1], W_PWR, "F.Cu", "+5V")
    add_poly(segs, [c2_1, (25.0, 22.0), (28.0, 25.0)], W_PWR, "F.Cu", "+5V")

    # Branch from (22.5, 15.8) up to C5.2 & J1.2, and left to RV1.1
    add_poly(segs, [(22.5, 15.8), (25.5, 12.8), c5_2], W_PWR, "F.Cu", "+5V")
    add_poly(segs, [c5_2, (27.54, 10.16), j1_2], W_PWR, "F.Cu", "+5V")
    add_poly(segs, [(18.25, 15.8), (12.96, 15.8), rv1_1], W_PWR, "F.Cu", "+5V")

    # Branch from J1.2 above J1 (Y=3.2 mm) over to R5.2 (LCD backlight +5V) — zero crossings!
    add_poly(segs, [j1_2, (27.54, 4.0), (28.54, 3.0), (64.5, 3.0), (65.5, 4.0), r5_2], W_PWR, "F.Cu", "+5V")

    # Lower +5V branch: drop a via near F1.2 at (19.5, 31.5) -> B.Cu trunk to BZ1.1, D4.K, and J7.2
    vias.append(ViaSpec(19.5, 31.5, "+5V", size=0.9, drill=0.45))
    add_poly(segs, [(19.5, 31.5), (19.5, 42.5), (12.0, 50.0), (12.0, 60.2), bz1_1], W_PWR, "B.Cu", "+5V")
    # Continue from BZ1.1 along bottom (Y=67.2 mm on B.Cu) to D4.K and J7.2!
    vias.append(ViaSpec(23.0, 65.5, "+5V", size=0.9, drill=0.45))
    add_poly(segs, [bz1_1, (11.2, 66.0), (12.4, 67.2), (21.3, 67.2), (23.0, 65.5)], W_PWR, "B.Cu", "+5V")
    add_poly(segs, [(23.0, 65.5), d4_k], W_PWR, "F.Cu", "+5V")
    add_poly(segs, [(23.0, 65.5), (24.7, 67.2), (40.5, 67.2), (42.04, 65.66), j7_2], W_PWR, "B.Cu", "+5V")

    # --- 6. LCD 4-Bit Parallel Bus (Zero crossings! Monotonic straight/45° F.Cu!) ---
    # RV1.2 (15.5, 13.04) -> J1.3 (30.08, 7.50) via clean B.Cu under C5/J1.2
    rv1_2 = p("RV1", "2")
    j1_3 = p("J1", "3")
    add_poly(segs, [rv1_2, (15.5, 14.5), (23.0, 14.5), (30.08, 7.5)], W_SIG, "B.Cu", "LCD_V0")

    # LCD_RS: U1.13 (33.08, 25.0) -> J1.4 (32.62, 7.5)
    u1_rs = p("U1", "13")
    j1_rs = p("J1", "4")
    add_poly(segs, [u1_rs, (33.08, 12.0), (32.62, 11.54), j1_rs], W_SIG, "F.Cu", "LCD_RS")

    # LCD_E: U1.12 (35.62, 25.0) -> R4.1 (37.0, 17.8) -> J1.6 (37.70, 7.5)
    u1_e = p("U1", "12")
    r4_1 = p("R4", "1")
    j1_e = p("J1", "6")
    add_poly(segs, [u1_e, (35.62, 19.18), (37.0, 17.8)], W_SIG, "F.Cu", "LCD_E")
    add_poly(segs, [r4_1, (37.0, 12.0), (37.7, 11.3), j1_e], W_SIG, "F.Cu", "LCD_E")

    # LCD_D4..D7 parallel 45-degree bus (all F.Cu, clean 1.80 mm perpendicular spacing, zero pad clipping!)
    bus_specs = [
        ("11", "11", "LCD_D4", 22.5),
        ("10", "12", "LCD_D5", 22.5),
        ("9",  "13", "LCD_D6", 22.5),
        ("8",  "14", "LCD_D7", 22.5),
    ]
    for u_pin, j_pin, net, knee_y in bus_specs:
        a = p("U1", u_pin)
        b = p("J1", j_pin)
        dx = b[0] - a[0]
        y_after_diag = knee_y - dx
        add_poly(segs, [a, (a[0], knee_y), (b[0], y_after_diag), b], W_SIG, "F.Cu", net)

    # LCD_BLA: R5.1 (63.5, 12.2) -> J1.15 (60.56, 7.5)
    r5_1 = p("R5", "1")
    j1_bla = p("J1", "15")
    add_poly(segs, [r5_1, (60.56, 9.26), j1_bla], W_DRV, "F.Cu", "LCD_BLA")

    # --- 7. +3V3 Power Rail (0.50 mm wide) ---
    # Nodes: U1.16 (28.0, 50.4), C3.1 (20.0, 53.8), C4.1 (23.0, 53.6), R3.1 (17.5, 46.5),
    #        R6.1 (67.5, 56.2), J6.1 (67.0, 62.5)
    u1_3v3 = p("U1", "16")
    c3_1 = p("C3", "1")
    c4_1 = p("C4", "1")
    r3_1 = p("R3", "1")
    r6_1 = p("R6", "1")
    j6_1 = p("J6", "1")

    add_poly(segs, [u1_3v3, (25.6, 50.4), (23.0, 53.0), c4_1], W_DRV, "F.Cu", "+3V3")
    add_poly(segs, [c4_1, (20.0, 53.6), c3_1], W_DRV, "F.Cu", "+3V3")
    add_poly(segs, [(23.0, 53.0), (21.5, 51.5), (21.5, 46.5), r3_1], W_DRV, "F.Cu", "+3V3")
    # Route +3V3 across to J6.1 and R6.1 along Y = 52.8 mm on B.Cu
    vias.append(ViaSpec(26.5, 52.8, "+3V3", size=0.85, drill=0.4))
    add_poly(segs, [(25.6, 50.4), (26.5, 51.3), (26.5, 52.8)], W_DRV, "F.Cu", "+3V3")
    add_poly(segs, [(26.5, 52.8), (64.5, 52.8), (67.0, 55.3), j6_1], W_DRV, "B.Cu", "+3V3")
    add_poly(segs, [j6_1, (67.0, 56.7), (67.5, 56.2), r6_1], W_SIG, "F.Cu", "+3V3")

    # Power LED R3.2 (15.5, 46.5) -> D3.2 (15.5, 49.5)
    r3_2 = p("R3", "2")
    d3_a = p("D3", "2")
    add_poly(segs, [r3_2, d3_a], W_SIG, "F.Cu", "PWR_LED_A")

    # --- 8. Buzzer NPN Driver Stage (GPIO15 -> R7 -> Q1 -> BZ1 + D4) ---
    u1_bz = p("U1", "17")    # (30.54, 50.4)
    r7_1 = p("R7", "1")      # (31.0, 55.2)
    r7_2 = p("R7", "2")      # (29.0, 55.2)
    r8_1 = p("R8", "1")      # (26.2, 58.5)
    q1_b = p("Q1", "1")      # (29.3, 62.95)
    q1_c = p("Q1", "3")      # (27.1, 62.0)
    bz1_2 = p("BZ1", "2")    # (18.8, 61.0)
    d4_a = p("D4", "2")      # (23.0, 59.35)

    add_poly(segs, [u1_bz, (30.54, 54.74), r7_1], W_SIG, "F.Cu", "BUZZER_CTRL")
    # BZ_BASE: R7.2 -> R8.1 on left, and R7.2 -> right around Q1.E (X=30.9) into Q1.B
    add_poly(segs, [r7_2, (28.0, 56.2), (28.0, 58.5), r8_1], W_SIG, "F.Cu", "BZ_BASE")
    add_poly(segs, [r7_2, (29.0, 56.6), (30.9, 58.5), (30.9, 62.95), q1_b], W_SIG, "F.Cu", "BZ_BASE")
    # BZ_MINUS connects Q1.C -> D4.A -> BZ1.2 (0.50 mm drive trace)
    add_poly(segs, [q1_c, (25.65, q1_c[1]), (23.0, d4_a[1]), d4_a], W_DRV, "F.Cu", "BZ_MINUS")
    add_poly(segs, [d4_a, (20.45, d4_a[1]), (18.8, bz1_2[1]), bz1_2], W_DRV, "F.Cu", "BZ_MINUS")

    # --- 9. Lock LED & Relay/Servo Header (GPIO2 -> R9 -> D5, and GPIO2 -> J7.1) ---
    u1_lk = p("U1", "18")   # (33.08, 50.4)
    r9_1 = p("R9", "1")     # (34.5, 55.2)
    r9_2 = p("R9", "2")     # (36.5, 55.2)
    d5_a = p("D5", "2")     # (36.5, 58.8)
    j7_1 = p("J7", "1")     # (39.5, 64.0)

    add_poly(segs, [u1_lk, (33.08, 53.78), r9_1], W_SIG, "F.Cu", "LOCK_CTRL")
    add_poly(segs, [r9_2, d5_a], W_SIG, "F.Cu", "LOCK_LED_A")
    # Route LOCK_CTRL from R9.1 around D5 left side down to J7.1
    add_poly(segs, [r9_1, (32.2, 57.5), (32.2, 62.0), (34.2, 64.0), j7_1], W_SIG, "F.Cu", "LOCK_CTRL")

    # --- 10. Setup / BOOT Button (GPIO0 -> SW1.1 & SW1.2) ---
    u1_bt = p("U1", "19")   # (35.62, 50.4)
    sw1_1 = p("SW1", "1")   # (50.75, 59.25)
    sw1_2 = p("SW1", "2")   # (50.75, 63.75)
    add_poly(segs, [u1_bt, (35.62, 51.8), (38.0, 54.18), (45.68, 54.18), sw1_1], W_SIG, "F.Cu", "BOOT_BTN")
    add_poly(segs, [sw1_1, sw1_2], W_SIG, "F.Cu", "BOOT_BTN")

    # --- 11. Hall Sensor A3144 (GPIO4 -> R6.2 -> J6.3 -> C6.1) ---
    u1_hl = p("U1", "20")   # (38.16, 50.4)
    r6_2 = p("R6", "2")     # (69.5, 56.2)
    j6_3 = p("J6", "3")     # (72.0, 62.5)
    c6_1 = p("C6", "1")     # (76.8, 60.5)
    add_poly(segs, [u1_hl, (38.16, 52.3), (38.66, 52.8), (66.1, 52.8), r6_2], W_SIG, "F.Cu", "HALL_DO")
    add_poly(segs, [r6_2, (72.0, 58.7), j6_3], W_SIG, "F.Cu", "HALL_DO")
    add_poly(segs, [j6_3, (74.8, 62.5), (76.8, 60.5), c6_1], W_SIG, "F.Cu", "HALL_DO")

    # --- 12. Direct GND stitching vias next to every SMD GND pad (connects to solid B.Cu GND plane) ---
    # Connect J4.A1 and J4.B1 directly to J4's THT GND shield tabs S1/S2 (clean, zero crossing with VBUS!)
    add_poly(segs, [p("J4", "A1"), (4.5, 22.8), p("J4", "S1")], 0.50, "F.Cu", "GND")
    add_poly(segs, [p("J4", "B1"), (4.5, 29.2), p("J4", "S2")], 0.50, "F.Cu", "GND")

    smd_gnd_targets = [
        ("R1", "2", (13.3, 22.8)),
        ("R2", "2", (13.3, 28.8)),
        ("C2", "2", (28.5, 20.5)),
        ("C5", "1", (21.8, 12.2)),
        ("R4", "2", (40.5, 17.8)),
        ("C3", "2", (20.0, 50.2)),
        ("C4", "2", (25.8, 55.2)),
        ("D3", "1", (17.5, 51.3)),
        ("R8", "2", (26.2, 54.6)),
        ("Q1", "2", (29.3, 59.3)),
        ("D5", "1", (33.5, 58.8)),
        ("C6", "2", (76.8, 56.5)),
    ]
    for ref, pin, via_xy in smd_gnd_targets:
        pad_xy = p(ref, pin)
        add_poly(segs, [pad_xy, via_xy], 0.40, "F.Cu", "GND")
        vias.append(ViaSpec(via_xy[0], via_xy[1], "GND", size=0.8, drill=0.4))

    # Extra perimeter GND stitching vias (outside RF antenna keepout & clear of rails!)
    for vx, vy in [(11.5, 6.0), (45.0, 12.5), (76.0, 7.5), (50.0, 37.5), (34.0, 37.5), (60.0, 66.5), (81.5, 62.5)]:
        vias.append(ViaSpec(vx, vy, "GND", size=0.8, drill=0.4))

    return segs, vias


# ---------------------------------------------------------------------------
# KiCad 8 .kicad_pcb Emitter
# ---------------------------------------------------------------------------

def emit_rounded_board_outline() -> str:
    """Emits Edge.Cuts rounded rectangle (90x70 mm, R=2 mm)."""
    w, h, r = BOARD_W, BOARD_H, CORNER_R
    # 4 straight sides + 4 quarter-circle arcs (start, mid, end)
    k = r * (1.0 - math.sqrt(2.0) / 2.0)
    lines = [
        f'  (gr_line (start {fnum(r)} 0) (end {fnum(w - r)} 0) (stroke (width 0.15) (type default)) (layer "Edge.Cuts") (uuid "{next_uuid("ec")}"))',
        f'  (gr_arc (start {fnum(w - r)} 0) (mid {fnum(w - k)} {fnum(k)}) (end {fnum(w)} {fnum(r)}) (stroke (width 0.15) (type default)) (layer "Edge.Cuts") (uuid "{next_uuid("ec")}"))',
        f'  (gr_line (start {fnum(w)} {fnum(r)}) (end {fnum(w)} {fnum(h - r)}) (stroke (width 0.15) (type default)) (layer "Edge.Cuts") (uuid "{next_uuid("ec")}"))',
        f'  (gr_arc (start {fnum(w)} {fnum(h - r)}) (mid {fnum(w - k)} {fnum(h - k)}) (end {fnum(w - r)} {fnum(h)}) (stroke (width 0.15) (type default)) (layer "Edge.Cuts") (uuid "{next_uuid("ec")}"))',
        f'  (gr_line (start {fnum(w - r)} {fnum(h)}) (end {fnum(r)} {fnum(h)}) (stroke (width 0.15) (type default)) (layer "Edge.Cuts") (uuid "{next_uuid("ec")}"))',
        f'  (gr_arc (start {fnum(r)} {fnum(h)}) (mid {fnum(k)} {fnum(h - k)}) (end 0 {fnum(h - r)}) (stroke (width 0.15) (type default)) (layer "Edge.Cuts") (uuid "{next_uuid("ec")}"))',
        f'  (gr_line (start 0 {fnum(h - r)}) (end 0 {fnum(r)}) (stroke (width 0.15) (type default)) (layer "Edge.Cuts") (uuid "{next_uuid("ec")}"))',
        f'  (gr_arc (start 0 {fnum(r)}) (mid {fnum(k)} {fnum(k)}) (end {fnum(r)} 0) (stroke (width 0.15) (type default)) (layer "Edge.Cuts") (uuid "{next_uuid("ec")}"))',
    ]
    return "\n".join(lines)


def emit_footprint(fp: FootprintSpec) -> str:
    out: list[str] = []
    out.append(f'  (footprint "{fp.lib_id}"')
    out.append('    (layer "F.Cu")')
    out.append(f'    (uuid "{next_uuid(fp.ref)}")')
    out.append(f'    (at {fnum(fp.x)} {fnum(fp.y)} {fnum(fp.rot)})')
    out.append(f'    (property "Reference" "{fp.ref}" (at {fnum(fp.ref_offset[0])} {fnum(fp.ref_offset[1])} 0) (layer "F.SilkS") (uuid "{next_uuid(fp.ref + "_ref")}") (effects (font (size 0.9 0.9) (thickness 0.15))))')
    out.append(f'    (property "Value" "{fp.value}" (at {fnum(fp.val_offset[0])} {fnum(fp.val_offset[1])} 0) (layer "F.Fab") (uuid "{next_uuid(fp.ref + "_val")}") (effects (font (size 0.8 0.8) (thickness 0.12))))')

    if fp.silk_rect:
        x1, y1, x2, y2 = fp.silk_rect
        out.append(f'    (fp_rect (start {fnum(x1)} {fnum(y1)}) (end {fnum(x2)} {fnum(y2)}) (stroke (width 0.15) (type solid)) (fill none) (layer "F.SilkS") (uuid "{next_uuid(fp.ref + "_sr")}"))')
    if fp.silk_circle:
        cx, cy, r = fp.silk_circle
        out.append(f'    (fp_circle (center {fnum(cx)} {fnum(cy)}) (end {fnum(cx + r)} {fnum(cy)}) (stroke (width 0.15) (type solid)) (fill none) (layer "F.SilkS") (uuid "{next_uuid(fp.ref + "_sc")}"))')
    if fp.courtyard:
        x1, y1, x2, y2 = fp.courtyard
        out.append(f'    (fp_rect (start {fnum(x1)} {fnum(y1)}) (end {fnum(x2)} {fnum(y2)}) (stroke (width 0.05) (type solid)) (fill none) (layer "F.CrtYd") (uuid "{next_uuid(fp.ref + "_cy")}"))')
    if fp.silk_note:
        out.append(f'    (fp_text user "{fp.silk_note}" (at 18.0 18.0 0) (layer "F.SilkS") (uuid "{next_uuid(fp.ref + "_note")}") (effects (font (size 0.85 0.85) (thickness 0.14))))')

    for pad in fp.pads:
        drill_s = f" (drill {fnum(pad.drill)})" if pad.drill > 0 else ""
        rr_s = " (roundrect_rratio 0.25)" if pad.shape == "roundrect" else ""
        net_s = f' (net {NET_ID[pad.net]} "{pad.net}")' if pad.net else ""
        out.append(
            f'    (pad "{pad.num}" {pad.pad_type} {pad.shape} '
            f'(at {fnum(pad.x)} {fnum(pad.y)} {fnum(fp.rot)}) '
            f'(size {fnum(pad.w)} {fnum(pad.h)}){drill_s} '
            f'(layers {pad.layers}){rr_s}{net_s} (uuid "{next_uuid(fp.ref + "_p" + pad.num)}"))'
        )
    out.append("  )")
    return "\n".join(out)


def generate_kicad_pcb(fps: list[FootprintSpec], segs: list[SegmentSpec], vias: list[ViaSpec]) -> str:
    parts: list[str] = [
        "(kicad_pcb",
        "  (version 20240108)",
        '  (generator "smartdoor_pcb_gen")',
        '  (generator_version "1.0")',
        "  (general",
        "    (thickness 1.6)",
        "    (legacy_teardrops no)",
        "  )",
        '  (paper "A4")',
        "  (title_block",
        '    (title "SmartDoor ESP32 Carrier PCB")',
        '    (date "2026-12-28")',
        '    (rev "1.0")',
        '    (comment 1 "ESP32 DevKit V1 30-Pin + LCD1602 4-bit + Hall A3144 + NPN Buzzer + Relay/Servo")',
        "  )",
        "  (layers",
        '    (0 "F.Cu" signal)',
        '    (31 "B.Cu" signal)',
        '    (32 "B.Adhes" user "B.Adhesive")',
        '    (33 "F.Adhes" user "F.Adhesive")',
        '    (34 "B.Paste" user)',
        '    (35 "F.Paste" user)',
        '    (36 "B.SilkS" user "B.Silkscreen")',
        '    (37 "F.SilkS" user "F.Silkscreen")',
        '    (38 "B.Mask" user)',
        '    (39 "F.Mask" user)',
        '    (44 "Edge.Cuts" user)',
        '    (46 "B.CrtYd" user "B.Courtyard")',
        '    (47 "F.CrtYd" user "F.Courtyard")',
        '    (48 "B.Fab" user)',
        '    (49 "F.Fab" user)',
        "  )",
        "  (setup",
        "    (pad_to_mask_clearance 0.05)",
        "    (allow_soldermask_bridges_in_footprints no)",
        "    (pcbplotparams",
        "      (layerselection 0x00010fc_ffffffff)",
        "      (plot_on_all_layers_selection 0x0000000_00000000)",
        "      (disableapertmacros no)",
        "      (usegerberextensions yes)",
        "      (usegerberattributes yes)",
        "      (usegerberadvancedattributes yes)",
        "      (creategerberjobfile yes)",
        "      (svgprecision 4)",
        "      (plotframeref no)",
        "      (viasonmask no)",
        "      (mode 1)",
        "      (useauxorigin no)",
        "      (hpglpennumber 1)",
        "      (hpglpenspeed 20)",
        "      (hpglpendiameter 15.000000)",
        "      (pdf_front_fp_property_popups yes)",
        "      (pdf_back_fp_property_popups yes)",
        "      (dxfpolygonmode yes)",
        "      (dxfimperialunits yes)",
        "      (dxfusepcbnewfont yes)",
        "      (psnegative no)",
        "      (psa4output no)",
        "      (plotreference yes)",
        "      (plotvalue yes)",
        "      (plotfptext yes)",
        "      (plotinvisibletext no)",
        "      (sketchpadsonfab no)",
        "      (subtractmaskfromsilk no)",
        "      (outputformat 1)",
        "      (mirror no)",
        "      (drillshape 1)",
        "      (scaleselection 1)",
        '      (outputdirectory "gerbers/")',
        "    )",
        "  )",
    ]

    # Nets
    for i, name in enumerate(NET_NAMES):
        parts.append(f'  (net {i} "{name}")')

    # Footprints
    for fp in fps:
        parts.append(emit_footprint(fp))

    # Board outline + Silkscreen title & antenna keepout note
    parts.append(emit_rounded_board_outline())
    parts.append(
        f'  (gr_text "SmartDoor v1.0 (ESP32 + WS)" (at 45.0 2.0 0) (layer "F.SilkS") '
        f'(uuid "{next_uuid("title_silk")}") (effects (font (size 1.2 1.2) (thickness 0.2))))'
    )
    parts.append(
        f'  (gr_text "RF ANTENNA KEEPOUT" (at 77.5 37.5 90) (layer "F.SilkS") '
        f'(uuid "{next_uuid("rf_silk")}") (effects (font (size 1.0 1.0) (thickness 0.16))))'
    )
    parts.append(
        f'  (gr_rect (start 66.0 22.5) (end 89.0 52.5) (stroke (width 0.15) (type dash)) '
        f'(fill none) (layer "F.SilkS") (uuid "{next_uuid("rf_box")}"))'
    )

    # Copper traces
    for s in segs:
        parts.append(
            f'  (segment (start {fnum(s.x1)} {fnum(s.y1)}) (end {fnum(s.x2)} {fnum(s.y2)}) '
            f'(width {fnum(s.width)}) (layer "{s.layer}") (net {NET_ID[s.net]}) (uuid "{next_uuid("seg")}"))'
        )

    # Vias
    for v in vias:
        parts.append(
            f'  (via (at {fnum(v.x)} {fnum(v.y)}) (size {fnum(v.size)}) (drill {fnum(v.drill)}) '
            f'(layers "F.Cu" "B.Cu") (net {NET_ID[v.net]}) (uuid "{next_uuid("via")}"))'
        )

    # RF Antenna Keepout Rule Area (No copper pour or tracks under WiFi PCB antenna)
    parts.append(
        f"""  (zone
    (net 0)
    (net_name "")
    (layers "F.Cu" "B.Cu")
    (uuid "{next_uuid("rf_keepout")}")
    (name "RF_ANTENNA_KEEPOUT")
    (hatch edge 0.5)
    (connect_pads (clearance 0))
    (min_thickness 0.25)
    (keepout (tracks not_allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints allowed))
    (fill (thermal_gap 0.5) (thermal_bridge_width 0.5))
    (polygon
      (pts
        (xy 66.0 22.5) (xy 89.2 22.5) (xy 89.2 52.5) (xy 66.0 52.5)
      )
    )
  )"""
    )

    # Solid B.Cu GND copper pour (with notch cutting out RF Antenna Keepout!)
    # Concave polygon around [0.6..89.4] x [0.6..69.4] excluding [66.0..89.4] x [22.5..52.5]
    parts.append(
        f"""  (zone
    (net {NET_ID["GND"]})
    (net_name "GND")
    (layer "B.Cu")
    (uuid "{next_uuid("gnd_bcu")}")
    (name "GND_PLANE_B")
    (hatch edge 0.5)
    (connect_pads (clearance 0.25))
    (min_thickness 0.25)
    (fill yes (thermal_gap 0.35) (thermal_bridge_width 0.4))
    (polygon
      (pts
        (xy 0.6 0.6) (xy 89.4 0.6) (xy 89.4 22.5) (xy 66.0 22.5)
        (xy 66.0 52.5) (xy 89.4 52.5) (xy 89.4 69.4) (xy 0.6 69.4)
      )
    )
    (filled_polygon
      (layer "B.Cu")
      (pts
        (xy 0.6 0.6) (xy 89.4 0.6) (xy 89.4 22.5) (xy 66.0 22.5)
        (xy 66.0 52.5) (xy 89.4 52.5) (xy 89.4 69.4) (xy 0.6 69.4)
      )
    )
  )"""
    )

    parts.append(")")
    return "\n".join(parts) + "\n"


# ---------------------------------------------------------------------------
# KiCad 8 .kicad_sch Emitter (Clean Orthogonally Wired Schematic — No Label Soup!)
# ---------------------------------------------------------------------------

def _sch_wire(x1: float, y1: float, x2: float, y2: float) -> str:
    return (
        f'  (wire (pts (xy {fnum(x1)} {fnum(y1)}) (xy {fnum(x2)} {fnum(y2)})) '
        f'(stroke (width 0) (type default)) (uuid "{next_uuid("w")}"))'
    )


def _sch_poly_wire(pts: list[tuple[float, float]]) -> list[str]:
    out = []
    for (x1, y1), (x2, y2) in zip(pts, pts[1:]):
        if math.hypot(x2 - x1, y2 - y1) > 1e-4:
            out.append(_sch_wire(x1, y1, x2, y2))
    return out


def _sch_junction(x: float, y: float) -> str:
    return f'  (junction (at {fnum(x)} {fnum(y)}) (diameter 0) (color 0 0 0 0) (uuid "{next_uuid("jnc")}"))'


def _sch_label(name: str, x: float, y: float, angle: float = 0.0) -> str:
    return (
        f'  (label "{name}" (at {fnum(x)} {fnum(y)} {fnum(angle)}) (fields_autoplaced yes) '
        f'(effects (font (size 1.27 1.27)) (justify left bottom)) (uuid "{next_uuid("lbl")}"))'
    )


def _sch_text(text: str, x: float, y: float, size: float = 2.0) -> str:
    return (
        f'  (text "{text}" (exclude_from_sim no) (at {fnum(x)} {fnum(y)} 0) '
        f'(effects (font (size {fnum(size)} {fnum(size)}) (bold yes)) (justify left)) '
        f'(uuid "{next_uuid("txt")}"))'
    )


def _sch_rect(x1: float, y1: float, x2: float, y2: float) -> str:
    return (
        f'  (rectangle (start {fnum(x1)} {fnum(y1)}) (end {fnum(x2)} {fnum(y2)}) '
        f'(stroke (width 0.25) (type dash) (color 100 100 120 1)) (fill (type none)) '
        f'(uuid "{next_uuid("rect")}"))'
    )


def _sch_sym_inst(
    lib_id: str,
    ref: str,
    val: str,
    fp: str,
    x: float,
    y: float,
    rot: float,
    pins: Iterable[str],
    ref_pos: tuple[float, float] | None = None,
    val_pos: tuple[float, float] | None = None,
    in_bom: bool = True,
) -> str:
    rx, ry = ref_pos if ref_pos else (x, y - 3.81)
    vx, vy = val_pos if val_pos else (x, y + 3.81)
    pin_lines = "\n".join(f'    (pin "{p}" (uuid "{next_uuid(ref + "_sp" + p)}"))' for p in pins)
    bom_s = "yes" if in_bom else "no"
    return f"""  (symbol
    (lib_id "{lib_id}")
    (at {fnum(x)} {fnum(y)} {fnum(rot)})
    (unit 1)
    (exclude_from_sim no)
    (in_bom {bom_s})
    (on_board yes)
    (dnp no)
    (uuid "{next_uuid("sym_" + ref)}")
    (property "Reference" "{ref}" (at {fnum(rx)} {fnum(ry)} 0) (effects (font (size 1.27 1.27))))
    (property "Value" "{val}" (at {fnum(vx)} {fnum(vy)} 0) (effects (font (size 1.27 1.27))))
    (property "Footprint" "{fp}" (at {fnum(x)} {fnum(y)} 0) (effects (font (size 1.27 1.27)) hide))
{pin_lines}
  )"""


def generate_kicad_sch() -> str:
    """Builds a clean, self-contained KiCad 8 schematic with embedded lib_symbols and orthogonal wiring."""
    # Embedded library symbols (self-contained so KiCad opens cleanly without missing lib warnings)
    lib_symbols = """  (lib_symbols
    (symbol "Device:R" (pin_numbers hide) (pin_names (offset 0)) (in_bom yes) (on_board yes)
      (property "Reference" "R" (at 2.032 0 90) (effects (font (size 1.27 1.27))))
      (property "Value" "R" (at 0 0 90) (effects (font (size 1.27 1.27))))
      (symbol "R_0_1"
        (rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none)))
      )
      (symbol "R_1_1"
        (pin passive line (at 0 3.81 270) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 0 -3.81 90) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Device:C" (pin_numbers hide) (pin_names (offset 0.254)) (in_bom yes) (on_board yes)
      (property "Reference" "C" (at 0.635 2.54 0) (effects (font (size 1.27 1.27))))
      (property "Value" "C" (at 0.635 -2.54 0) (effects (font (size 1.27 1.27))))
      (symbol "C_0_1"
        (polyline (pts (xy -2.032 -0.762) (xy 2.032 -0.762)) (stroke (width 0.508) (type default)) (fill (type none)))
        (polyline (pts (xy -2.032 0.762) (xy 2.032 0.762)) (stroke (width 0.508) (type default)) (fill (type none)))
      )
      (symbol "C_1_1"
        (pin passive line (at 0 3.81 270) (length 2.794) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 0 -3.81 90) (length 2.794) (name "~" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Device:D" (pin_numbers hide) (pin_names (offset 1.016) hide) (in_bom yes) (on_board yes)
      (property "Reference" "D" (at 0 2.54 0) (effects (font (size 1.27 1.27))))
      (property "Value" "D" (at 0 -2.54 0) (effects (font (size 1.27 1.27))))
      (symbol "D_0_1"
        (polyline (pts (xy -1.27 1.27) (xy -1.27 -1.27)) (stroke (width 0.254) (type default)) (fill (type none)))
        (polyline (pts (xy 1.27 1.27) (xy 1.27 -1.27) (xy -1.27 0) (xy 1.27 1.27)) (stroke (width 0.254) (type default)) (fill (type none)))
      )
      (symbol "D_1_1"
        (pin passive line (at -3.81 0 0) (length 2.54) (name "K" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 3.81 0 180) (length 2.54) (name "A" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Device:Fuse" (pin_numbers hide) (pin_names (offset 0)) (in_bom yes) (on_board yes)
      (property "Reference" "F" (at 2.032 0 90) (effects (font (size 1.27 1.27))))
      (property "Value" "Fuse" (at -1.905 0 90) (effects (font (size 1.27 1.27))))
      (symbol "Fuse_0_1"
        (rectangle (start -0.762 -2.54) (end 0.762 2.54) (stroke (width 0.254) (type default)) (fill (type none)))
        (polyline (pts (xy 0 2.54) (xy 0 -2.54)) (stroke (width 0) (type default)) (fill (type none)))
      )
      (symbol "Fuse_1_1"
        (pin passive line (at 0 3.81 270) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 0 -3.81 90) (length 1.27) (name "~" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Device:R_Potentiometer" (pin_names (offset 0.508) hide) (in_bom yes) (on_board yes)
      (property "Reference" "RV" (at -2.54 0 90) (effects (font (size 1.27 1.27))))
      (property "Value" "10k" (at -4.572 0 90) (effects (font (size 1.27 1.27))))
      (symbol "R_Potentiometer_0_1"
        (rectangle (start -1.016 -2.54) (end 1.016 2.54) (stroke (width 0.254) (type default)) (fill (type none)))
      )
      (symbol "R_Potentiometer_1_1"
        (pin passive line (at 0 5.08 270) (length 2.54) (name "1" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 3.81 0 180) (length 2.794) (name "2" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 0 -5.08 90) (length 2.54) (name "3" (effects (font (size 1.27 1.27)))) (number "3" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Device:Q_NPN_BEC" (pin_names (offset 0.508) hide) (in_bom yes) (on_board yes)
      (property "Reference" "Q" (at 3.81 1.27 0) (effects (font (size 1.27 1.27))))
      (property "Value" "S8050" (at 3.81 -1.27 0) (effects (font (size 1.27 1.27))))
      (symbol "Q_NPN_BEC_0_1"
        (polyline (pts (xy -1.27 1.778) (xy -1.27 -1.778)) (stroke (width 0.508) (type default)) (fill (type none)))
        (polyline (pts (xy -1.27 0.762) (xy 1.27 2.54)) (stroke (width 0.254) (type default)) (fill (type none)))
        (polyline (pts (xy -1.27 -0.762) (xy 1.27 -2.54)) (stroke (width 0.254) (type default)) (fill (type none)))
      )
      (symbol "Q_NPN_BEC_1_1"
        (pin input line (at -3.81 0 0) (length 2.54) (name "B" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 1.27 -5.08 90) (length 2.54) (name "E" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 1.27 5.08 270) (length 2.54) (name "C" (effects (font (size 1.27 1.27)))) (number "3" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Device:Buzzer" (pin_names (offset 0.508)) (in_bom yes) (on_board yes)
      (property "Reference" "BZ" (at 3.81 1.27 0) (effects (font (size 1.27 1.27))))
      (property "Value" "Buzzer" (at 3.81 -1.27 0) (effects (font (size 1.27 1.27))))
      (symbol "Buzzer_0_1"
        (circle (center 0 0) (radius 2.54) (stroke (width 0.254) (type default)) (fill (type background)))
      )
      (symbol "Buzzer_1_1"
        (pin passive line (at 0 5.08 270) (length 2.54) (name "+" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 0 -5.08 90) (length 2.54) (name "-" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Switch:SW_Push" (pin_names (offset 1.016) hide) (in_bom yes) (on_board yes)
      (property "Reference" "SW" (at 0 3.81 0) (effects (font (size 1.27 1.27))))
      (property "Value" "SW_Push" (at 0 -3.81 0) (effects (font (size 1.27 1.27))))
      (symbol "SW_Push_0_1"
        (polyline (pts (xy -2.54 0) (xy 2.54 1.27)) (stroke (width 0.254) (type default)) (fill (type none)))
      )
      (symbol "SW_Push_1_1"
        (pin passive line (at -5.08 0 0) (length 2.54) (name "1" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
        (pin passive line (at 5.08 0 180) (length 2.54) (name "3" (effects (font (size 1.27 1.27)))) (number "3" (effects (font (size 1.27 1.27)))))
      )
    )
    (symbol "Connector:Conn_01x02" (pin_names (offset 1.016)) (in_bom yes) (on_board yes)
      (property "Reference" "J" (at 0 3.81 0) (effects (font (size 1.27 1.27))))
      (property "Value" "Conn_01x02" (at 0 -5.08 0) (effects (font (size 1.27 1.27))))
      (symbol "Conn_01x02_0_1"
        (rectangle (start -2.54 2.54) (end 2.54 -3.81) (stroke (width 0.254) (type default)) (fill (type background)))
      )
      (symbol "Conn_01x02_1_1"
        (pin passive line (at 5.08 1.27 180) (length 2.54) (name "5V" (effects (font (size 1.1 1.1)))) (number "1" (effects (font (size 1.1 1.1)))))
        (pin passive line (at 5.08 -1.27 180) (length 2.54) (name "GND" (effects (font (size 1.1 1.1)))) (number "2" (effects (font (size 1.1 1.1)))))
      )
    )
    (symbol "Connector:Conn_01x03" (pin_names (offset 1.016)) (in_bom yes) (on_board yes)
      (property "Reference" "J" (at 0 5.08 0) (effects (font (size 1.27 1.27))))
      (property "Value" "Conn_01x03" (at 0 -6.35 0) (effects (font (size 1.27 1.27))))
      (symbol "Conn_01x03_0_1"
        (rectangle (start -2.54 3.81) (end 2.54 -5.08) (stroke (width 0.254) (type default)) (fill (type background)))
      )
      (symbol "Conn_01x03_1_1"
        (pin passive line (at -5.08 2.54 0) (length 2.54) (name "1" (effects (font (size 1.1 1.1)))) (number "1" (effects (font (size 1.1 1.1)))))
        (pin passive line (at -5.08 0 0) (length 2.54) (name "2" (effects (font (size 1.1 1.1)))) (number "2" (effects (font (size 1.1 1.1)))))
        (pin passive line (at -5.08 -2.54 0) (length 2.54) (name "3" (effects (font (size 1.1 1.1)))) (number "3" (effects (font (size 1.1 1.1)))))
      )
    )
    (symbol "Connector:USB_C_Power" (pin_names (offset 1.016)) (in_bom yes) (on_board yes)
      (property "Reference" "J" (at 0 6.35 0) (effects (font (size 1.27 1.27))))
      (property "Value" "USB-C" (at 0 -7.62 0) (effects (font (size 1.27 1.27))))
      (symbol "USB_C_Power_0_1"
        (rectangle (start -3.81 5.08) (end 3.81 -6.35) (stroke (width 0.254) (type default)) (fill (type background)))
      )
      (symbol "USB_C_Power_1_1"
        (pin power_out line (at 6.35 2.54 180) (length 2.54) (name "VBUS" (effects (font (size 1.1 1.1)))) (number "A4" (effects (font (size 1.1 1.1)))))
        (pin passive line (at 6.35 0 180) (length 2.54) (name "CC1" (effects (font (size 1.1 1.1)))) (number "A5" (effects (font (size 1.1 1.1)))))
        (pin passive line (at 6.35 -2.54 180) (length 2.54) (name "CC2" (effects (font (size 1.1 1.1)))) (number "B5" (effects (font (size 1.1 1.1)))))
        (pin power_in line (at 6.35 -5.08 180) (length 2.54) (name "GND" (effects (font (size 1.1 1.1)))) (number "A1" (effects (font (size 1.1 1.1)))))
      )
    )
    (symbol "Display:LCD1602_4Bit" (pin_names (offset 1.016)) (in_bom yes) (on_board yes)
      (property "Reference" "J" (at 0 17.78 0) (effects (font (size 1.27 1.27))))
      (property "Value" "LCD1602" (at 0 -17.78 0) (effects (font (size 1.27 1.27))))
      (symbol "LCD1602_4Bit_0_1"
        (rectangle (start -7.62 16.51) (end 7.62 -16.51) (stroke (width 0.254) (type default)) (fill (type background)))
      )
      (symbol "LCD1602_4Bit_1_1"
        (pin power_in line (at -10.16 12.7 0) (length 2.54) (name "VSS" (effects (font (size 1.1 1.1)))) (number "1" (effects (font (size 1.1 1.1)))))
        (pin power_in line (at -10.16 10.16 0) (length 2.54) (name "VDD" (effects (font (size 1.1 1.1)))) (number "2" (effects (font (size 1.1 1.1)))))
        (pin input line (at -10.16 7.62 0) (length 2.54) (name "V0" (effects (font (size 1.1 1.1)))) (number "3" (effects (font (size 1.1 1.1)))))
        (pin input line (at -10.16 5.08 0) (length 2.54) (name "RS" (effects (font (size 1.1 1.1)))) (number "4" (effects (font (size 1.1 1.1)))))
        (pin input line (at -10.16 2.54 0) (length 2.54) (name "RW" (effects (font (size 1.1 1.1)))) (number "5" (effects (font (size 1.1 1.1)))))
        (pin input line (at -10.16 0 0) (length 2.54) (name "E" (effects (font (size 1.1 1.1)))) (number "6" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at -10.16 -2.54 0) (length 2.54) (name "D4" (effects (font (size 1.1 1.1)))) (number "11" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at -10.16 -5.08 0) (length 2.54) (name "D5" (effects (font (size 1.1 1.1)))) (number "12" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at -10.16 -7.62 0) (length 2.54) (name "D6" (effects (font (size 1.1 1.1)))) (number "13" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at -10.16 -10.16 0) (length 2.54) (name "D7" (effects (font (size 1.1 1.1)))) (number "14" (effects (font (size 1.1 1.1)))))
        (pin passive line (at -10.16 -12.7 0) (length 2.54) (name "A(BL+)" (effects (font (size 1.1 1.1)))) (number "15" (effects (font (size 1.1 1.1)))))
        (pin passive line (at -10.16 -15.24 0) (length 2.54) (name "K(BL-)" (effects (font (size 1.1 1.1)))) (number "16" (effects (font (size 1.1 1.1)))))
      )
    )
    (symbol "RF_Module:ESP32_DevKit_V1" (pin_names (offset 1.016)) (in_bom yes) (on_board yes)
      (property "Reference" "U" (at 0 21.59 0) (effects (font (size 1.27 1.27))))
      (property "Value" "ESP32-DevKit-V1" (at 0 -21.59 0) (effects (font (size 1.27 1.27))))
      (symbol "ESP32_DevKit_V1_0_1"
        (rectangle (start -12.7 20.32) (end 12.7 -20.32) (stroke (width 0.254) (type default)) (fill (type background)))
      )
      (symbol "ESP32_DevKit_V1_1_1"
        (pin power_in line (at -15.24 15.24 0) (length 2.54) (name "VIN(5V)" (effects (font (size 1.1 1.1)))) (number "15" (effects (font (size 1.1 1.1)))))
        (pin power_in line (at -15.24 10.16 0) (length 2.54) (name "GND" (effects (font (size 1.1 1.1)))) (number "14" (effects (font (size 1.1 1.1)))))
        (pin power_out line (at -15.24 5.08 0) (length 2.54) (name "3V3" (effects (font (size 1.1 1.1)))) (number "16" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at -15.24 -2.54 0) (length 2.54) (name "GPIO15(BZ)" (effects (font (size 1.1 1.1)))) (number "17" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at -15.24 -7.62 0) (length 2.54) (name "GPIO2(LOCK)" (effects (font (size 1.1 1.1)))) (number "18" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at -15.24 -12.7 0) (length 2.54) (name "GPIO0(BOOT)" (effects (font (size 1.1 1.1)))) (number "19" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at -15.24 -17.78 0) (length 2.54) (name "GPIO4(HALL)" (effects (font (size 1.1 1.1)))) (number "20" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at 15.24 12.7 180) (length 2.54) (name "GPIO13(RS)" (effects (font (size 1.1 1.1)))) (number "13" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at 15.24 7.62 180) (length 2.54) (name "GPIO12(E)" (effects (font (size 1.1 1.1)))) (number "12" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at 15.24 2.54 180) (length 2.54) (name "GPIO14(D4)" (effects (font (size 1.1 1.1)))) (number "11" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at 15.24 -2.54 180) (length 2.54) (name "GPIO27(D5)" (effects (font (size 1.1 1.1)))) (number "10" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at 15.24 -7.62 180) (length 2.54) (name "GPIO26(D6)" (effects (font (size 1.1 1.1)))) (number "9" (effects (font (size 1.1 1.1)))))
        (pin bidirectional line (at 15.24 -12.7 180) (length 2.54) (name "GPIO25(D7)" (effects (font (size 1.1 1.1)))) (number "8" (effects (font (size 1.1 1.1)))))
      )
    )
  )"""

    items: list[str] = []

    # Functional block frames (A3 landscape: 297 x 210 mm)
    items.append(_sch_rect(12.7, 15.24, 114.3, 93.98))
    items.append(_sch_text("1. POWER INPUT (USB-C / 5V DC) & PROTECTION", 15.24, 19.05, 1.8))

    items.append(_sch_rect(119.38, 15.24, 284.48, 119.38))
    items.append(_sch_text("2. ESP32 DEVKIT V1 (30-PIN) & LCD1602 (4-BIT PARALLEL)", 121.92, 19.05, 1.8))

    items.append(_sch_rect(12.7, 99.06, 114.3, 195.58))
    items.append(_sch_text("3. ACTIVE BUZZER NPN DRIVER (GPIO15) & LOCK/RELAY (GPIO2)", 15.24, 102.87, 1.8))

    items.append(_sch_rect(119.38, 124.46, 284.48, 195.58))
    items.append(_sch_text("4. HALL SENSOR A3144 (GPIO4) & SETUP BUTTON (GPIO0)", 121.92, 128.27, 1.8))

    # --- Block 1: Power Supply (Orthogonally wired) ---
    # J4 USB-C at (27.94, 40.64): A4=(34.29,38.1), A5=(34.29,40.64), B5=(34.29,43.18), A1=(34.29,45.72)
    items.append(_sch_sym_inst("Connector:USB_C_Power", "J4", "USB-C_5V", "Connector_USB:USB_C_Receptacle_HRO_TYPE-C-31-M-17", 27.94, 40.64, 0, ["A4", "A5", "B5", "A1"], (27.94, 33.02), (27.94, 49.53)))
    # R1 (5.1k) at (43.18, 49.53) rot 0: pin1=(43.18,45.72), pin2=(43.18,53.34) -> KiCad sch Y+ is DOWN!
    # Note: In KiCad schematic coordinates, symbol pin (at 0 3.81) is UP (y - 3.81 in sheet coords)!
    items.append(_sch_sym_inst("Device:R", "R1", "5.1k", "Resistor_SMD:R_0805_2012Metric", 43.18, 49.53, 0, ["1", "2"], (46.2, 48.5), (46.2, 51.0)))
    items.append(_sch_sym_inst("Device:R", "R2", "5.1k", "Resistor_SMD:R_0805_2012Metric", 50.80, 49.53, 0, ["1", "2"], (53.8, 48.5), (53.8, 51.0)))
    items.extend(_sch_poly_wire([(34.29, 40.64), (43.18, 40.64), (43.18, 45.72)]))
    items.extend(_sch_poly_wire([(34.29, 43.18), (50.80, 43.18), (50.80, 45.72)]))
    items.extend(_sch_poly_wire([(34.29, 45.72), (38.10, 45.72), (38.10, 58.42), (43.18, 58.42), (43.18, 53.34)]))
    items.extend(_sch_poly_wire([(43.18, 58.42), (50.80, 58.42), (50.80, 53.34)]))
    items.append(_sch_junction(43.18, 58.42))
    items.append(_sch_label("GND", 38.10, 58.42))

    # D1 (SS34) at (58.42, 38.10) rot 180 -> pin2(A) left at (54.61,38.10), pin1(K) right at (62.23,38.10)
    items.append(_sch_sym_inst("Device:D", "D1", "SS34", "Diode_SMD:D_SMA", 58.42, 38.10, 180, ["1", "2"], (58.42, 34.5), (58.42, 41.5)))
    items.extend(_sch_poly_wire([(34.29, 38.10), (54.61, 38.10)]))
    items.append(_sch_label("VBUS_IN", 43.18, 38.10))

    # J5 Screw Terminal at (27.94, 71.12): pin1(5V)=(33.02,69.85), pin2(GND)=(33.02,72.39)
    items.append(_sch_sym_inst("Connector:Conn_01x02", "J5", "5V_DC_IN", "TerminalBlock_Phoenix:TerminalBlock_Phoenix_MKDS-1,5-2-5.08_1x02_P5.08mm_Horizontal", 27.94, 71.12, 0, ["1", "2"], (27.94, 65.5), (27.94, 77.5)))
    items.append(_sch_sym_inst("Device:D", "D2", "SS34", "Diode_SMD:D_SMA", 58.42, 69.85, 180, ["1", "2"], (58.42, 66.2), (58.42, 73.2)))
    items.extend(_sch_poly_wire([(33.02, 69.85), (54.61, 69.85)]))
    items.append(_sch_label("VEXT_5V", 43.18, 69.85))
    items.extend(_sch_poly_wire([(33.02, 72.39), (38.10, 72.39), (38.10, 83.82), (104.14, 83.82)]))
    items.append(_sch_label("GND", 40.64, 83.82))

    # OR node -> F1 (1A PTC) -> +5V bus + C1, C2
    items.append(_sch_sym_inst("Device:Fuse", "F1", "1A_PTC", "Fuse:Fuse_1206_3216Metric", 76.20, 38.10, 90, ["1", "2"], (76.20, 34.5), (76.20, 41.5)))
    items.extend(_sch_poly_wire([(62.23, 38.10), (72.39, 38.10)]))
    items.extend(_sch_poly_wire([(62.23, 69.85), (67.31, 69.85), (67.31, 38.10)]))
    items.append(_sch_junction(67.31, 38.10))
    items.append(_sch_label("V5_OR", 67.31, 53.34))

    items.append(_sch_sym_inst("Device:C", "C1", "100uF/16V", "Capacitor_THT:CP_Radial_D6.3mm_P2.50mm", 88.90, 58.42, 0, ["1", "2"], (92.2, 57.0), (92.2, 60.0)))
    items.append(_sch_sym_inst("Device:C", "C2", "100nF", "Capacitor_SMD:C_0805_2012Metric", 104.14, 58.42, 0, ["1", "2"], (107.4, 57.0), (107.4, 60.0)))
    items.extend(_sch_poly_wire([(80.01, 38.10), (104.14, 38.10), (104.14, 54.61)]))
    items.extend(_sch_poly_wire([(88.90, 38.10), (88.90, 54.61)]))
    items.append(_sch_junction(88.90, 38.10))
    items.append(_sch_label("+5V", 96.52, 38.10))
    items.extend(_sch_poly_wire([(88.90, 62.23), (88.90, 83.82)]))
    items.extend(_sch_poly_wire([(104.14, 62.23), (104.14, 83.82)]))
    items.append(_sch_junction(88.90, 83.82))

    # --- Block 2: ESP32 DevKit V1 + LCD1602 4-bit Parallel (Direct orthogonal bus!) ---
    # U1 at (167.64, 60.96)
    items.append(_sch_sym_inst("RF_Module:ESP32_DevKit_V1", "U1", "ESP32-DevKit-V1-30P", "RF_Module:ESP32_DevKit_V1_30Pin", 167.64, 60.96, 0, ["15", "14", "16", "17", "18", "19", "20", "13", "12", "11", "10", "9", "8"], (167.64, 38.10), (167.64, 83.82)))
    # Power & 3V3 decoupling on U1 left
    items.extend(_sch_poly_wire([(152.40, 45.72), (132.08, 45.72)]))
    items.append(_sch_label("+5V", 132.08, 45.72))
    items.extend(_sch_poly_wire([(152.40, 50.80), (132.08, 50.80)]))
    items.append(_sch_label("GND", 132.08, 50.80))
    items.extend(_sch_poly_wire([(152.40, 55.88), (124.46, 55.88)]))
    items.append(_sch_label("+3V3", 124.46, 55.88))

    # C3, C4, R3, D3 on +3V3 rail near U1
    items.append(_sch_sym_inst("Device:C", "C3", "10uF", "Capacitor_SMD:C_0805_2012Metric", 137.16, 66.04, 0, ["1", "2"], (140.2, 64.8), (140.2, 67.3)))
    items.append(_sch_sym_inst("Device:C", "C4", "100nF", "Capacitor_SMD:C_0805_2012Metric", 144.78, 66.04, 0, ["1", "2"], (147.8, 64.8), (147.8, 67.3)))
    items.extend(_sch_poly_wire([(137.16, 55.88), (137.16, 62.23)]))
    items.extend(_sch_poly_wire([(144.78, 55.88), (144.78, 62.23)]))
    items.append(_sch_junction(137.16, 55.88))
    items.append(_sch_junction(144.78, 55.88))
    items.extend(_sch_poly_wire([(137.16, 69.85), (137.16, 73.66), (144.78, 73.66), (144.78, 69.85)]))
    items.append(_sch_label("GND", 137.16, 73.66))

    items.append(_sch_sym_inst("Device:R", "R3", "1k", "Resistor_SMD:R_0805_2012Metric", 127.00, 66.04, 0, ["1", "2"], (122.0, 64.8), (122.0, 67.3)))
    items.append(_sch_sym_inst("Device:D", "D3", "LED_Green", "LED_SMD:LED_0805_2012Metric", 127.00, 76.20, 90, ["1", "2"], (122.0, 75.0), (122.0, 77.5)))
    items.extend(_sch_poly_wire([(127.00, 55.88), (127.00, 62.23)]))
    items.append(_sch_junction(127.00, 55.88))
    items.extend(_sch_poly_wire([(127.00, 69.85), (127.00, 72.39)]))
    items.extend(_sch_poly_wire([(127.00, 80.01), (127.00, 83.82)]))
    items.append(_sch_label("GND", 127.00, 83.82))

    # U1 GPIO breakout labels on lower-left (connecting cleanly to Blocks 3 & 4)
    for gy, lname in [(63.50, "BUZZER_CTRL"), (68.58, "LOCK_CTRL"), (73.66, "BOOT_BTN"), (78.74, "HALL_DO")]:
        items.extend(_sch_poly_wire([(152.40, gy), (142.24, gy)]))
        items.append(_sch_label(lname, 142.24, gy))

    # J1 LCD1602 at (259.08, 60.96): pins on left X = 248.92
    # Y positions of J1 pins: VSS=48.26, VDD=50.80, V0=53.34, RS=55.88, RW=58.42, E=60.96,
    #                         D4=63.50, D5=66.04, D6=68.58, D7=71.12, A=73.66, K=76.20
    items.append(_sch_sym_inst("Display:LCD1602_4Bit", "J1", "LCD1602_16P", "Connector_PinHeader_2.54mm:PinHeader_1x16_P2.54mm_Vertical", 259.08, 60.96, 0, ["1", "2", "3", "4", "5", "6", "11", "12", "13", "14", "15", "16"], (259.08, 41.91), (259.08, 80.01)))

    # Direct orthogonal wires from U1 right pins (X=182.88) to J1 left pins (X=248.92)!
    # U1 right pins: RS=48.26, E=53.34, D4=58.42, D5=63.50, D6=68.58, D7=73.66
    lcd_wires = [
        (48.26, 55.88, 200.66, "LCD_RS"),
        (53.34, 60.96, 205.74, "LCD_E"),
        (58.42, 63.50, 210.82, "LCD_D4"),
        (63.50, 66.04, 215.90, "LCD_D5"),
        (68.58, 68.58, 220.98, "LCD_D6"),
        (73.66, 71.12, 226.06, "LCD_D7"),
    ]
    for uy, jy, bend_x, lname in lcd_wires:
        items.extend(_sch_poly_wire([(182.88, uy), (bend_x, uy), (bend_x, jy), (248.92, jy)]))
        items.append(_sch_label(lname, 185.42, uy))

    # R4 (10k GPIO12 pull-down) tapped directly onto LCD_E wire at (205.74, 53.34)!
    items.append(_sch_sym_inst("Device:R", "R4", "10k", "Resistor_SMD:R_0805_2012Metric", 195.58, 93.98, 0, ["1", "2"], (199.0, 92.7), (199.0, 95.3)))
    items.extend(_sch_poly_wire([(195.58, 53.34), (195.58, 90.17)]))
    items.append(_sch_junction(195.58, 53.34))
    items.extend(_sch_poly_wire([(195.58, 97.79), (195.58, 101.60)]))
    items.append(_sch_label("GND", 195.58, 101.60))

    # RV1 Contrast Pot at (231.14, 38.10): wiper pin2 at (234.95, 38.10) -> J1.V0 (248.92, 53.34)
    items.append(_sch_sym_inst("Device:R_Potentiometer", "RV1", "10k", "Potentiometer_THT:Potentiometer_Bourns_3362P_Vertical", 231.14, 38.10, 0, ["1", "2", "3"], (225.5, 36.8), (225.5, 39.4)))
    items.extend(_sch_poly_wire([(231.14, 33.02), (231.14, 27.94), (243.84, 27.94), (243.84, 50.80), (248.92, 50.80)]))
    items.append(_sch_label("+5V", 233.68, 27.94))
    items.extend(_sch_poly_wire([(234.95, 38.10), (241.30, 38.10), (241.30, 53.34), (248.92, 53.34)]))
    items.append(_sch_label("LCD_V0", 236.22, 38.10))
    items.extend(_sch_poly_wire([(231.14, 43.18), (231.14, 48.26), (248.92, 48.26)]))
    items.append(_sch_label("GND", 233.68, 48.26))
    # J1.RW -> GND, C5 decoupling, R5 backlight resistor, J1.K -> GND
    items.extend(_sch_poly_wire([(248.92, 58.42), (238.76, 58.42), (238.76, 48.26)]))
    items.append(_sch_junction(238.76, 48.26))
    items.append(_sch_sym_inst("Device:C", "C5", "100nF", "Capacitor_SMD:C_0805_2012Metric", 264.16, 38.10, 0, ["1", "2"], (267.5, 36.8), (267.5, 39.4)))
    items.extend(_sch_poly_wire([(243.84, 27.94), (264.16, 27.94), (264.16, 34.29)]))
    items.append(_sch_junction(243.84, 27.94))
    items.extend(_sch_poly_wire([(264.16, 41.91), (264.16, 44.45)]))
    items.append(_sch_label("GND", 264.16, 44.45))

    items.append(_sch_sym_inst("Device:R", "R5", "100R", "Resistor_SMD:R_0805_2012Metric", 238.76, 86.36, 0, ["1", "2"], (233.5, 85.1), (233.5, 87.6)))
    items.extend(_sch_poly_wire([(248.92, 73.66), (238.76, 73.66), (238.76, 82.55)]))
    items.append(_sch_label("LCD_BLA", 240.03, 73.66))
    items.extend(_sch_poly_wire([(238.76, 90.17), (238.76, 93.98)]))
    items.append(_sch_label("+5V", 238.76, 93.98))
    items.extend(_sch_poly_wire([(248.92, 76.20), (243.84, 76.20), (243.84, 81.28)]))
    items.append(_sch_label("GND", 243.84, 81.28))

    # --- Block 3: Active Buzzer NPN Driver & Lock LED / Relay Header ---
    items.append(_sch_sym_inst("Device:R", "R7", "1k", "Resistor_SMD:R_0805_2012Metric", 33.02, 134.62, 90, ["1", "2"], (33.02, 131.0), (33.02, 138.0)))
    items.append(_sch_sym_inst("Device:R", "R8", "10k", "Resistor_SMD:R_0805_2012Metric", 43.18, 144.78, 0, ["1", "2"], (46.2, 143.5), (46.2, 146.0)))
    items.append(_sch_sym_inst("Device:Q_NPN_BEC", "Q1", "S8050", "Package_TO_SOT_SMD:SOT-23", 55.88, 134.62, 0, ["1", "2", "3"], (59.7, 133.3), (59.7, 135.9)))
    items.append(_sch_sym_inst("Device:Buzzer", "BZ1", "ActiveBuzzer_5V", "Buzzer_Beeper:Buzzer_12x9.5RM7.6", 57.15, 119.38, 0, ["1", "2"], (61.5, 118.1), (61.5, 120.6)))
    items.append(_sch_sym_inst("Device:D", "D4", "1N4148W", "Diode_SMD:D_SOD-123", 76.20, 119.38, 270, ["1", "2"], (80.0, 118.1), (80.0, 120.6)))

    items.extend(_sch_poly_wire([(20.32, 134.62), (29.21, 134.62)]))
    items.append(_sch_label("BUZZER_CTRL", 20.32, 134.62))
    items.extend(_sch_poly_wire([(36.83, 134.62), (52.07, 134.62)]))
    items.extend(_sch_poly_wire([(43.18, 134.62), (43.18, 140.97)]))
    items.append(_sch_junction(43.18, 134.62))
    items.append(_sch_label("BZ_BASE", 44.45, 134.62))
    items.extend(_sch_poly_wire([(43.18, 148.59), (43.18, 152.40), (57.15, 152.40), (57.15, 139.70)]))
    items.append(_sch_label("GND", 45.72, 152.40))
    items.extend(_sch_poly_wire([(57.15, 129.54), (57.15, 124.46)]))
    items.extend(_sch_poly_wire([(57.15, 127.00), (76.20, 127.00), (76.20, 123.19)]))
    items.append(_sch_junction(57.15, 127.00))
    items.append(_sch_label("BZ_MINUS", 63.50, 127.00))
    items.extend(_sch_poly_wire([(57.15, 114.30), (57.15, 111.76), (76.20, 111.76), (76.20, 115.57)]))
    items.append(_sch_label("+5V", 63.50, 111.76))

    # Lock LED + J7 Relay/Servo Header
    items.append(_sch_sym_inst("Device:R", "R9", "220R", "Resistor_SMD:R_0805_2012Metric", 38.10, 170.18, 90, ["1", "2"], (38.10, 166.5), (38.10, 173.5)))
    items.append(_sch_sym_inst("Device:D", "D5", "LED_Red", "LED_SMD:LED_0805_2012Metric", 53.34, 170.18, 180, ["1", "2"], (53.34, 166.5), (53.34, 173.5)))
    items.append(_sch_sym_inst("Connector:Conn_01x03", "J7", "RELAY_SERVO", "Connector_PinHeader_2.54mm:PinHeader_1x03_P2.54mm_Vertical", 96.52, 177.80, 0, ["1", "2", "3"], (96.52, 171.5), (96.52, 184.5)))
    items.extend(_sch_poly_wire([(20.32, 170.18), (34.29, 170.18)]))
    items.append(_sch_label("LOCK_CTRL", 20.32, 170.18))
    items.extend(_sch_poly_wire([(41.91, 170.18), (49.53, 170.18)]))
    items.extend(_sch_poly_wire([(57.15, 170.18), (63.50, 170.18), (63.50, 180.34), (91.44, 180.34)]))
    items.append(_sch_label("GND", 66.04, 180.34))
    items.extend(_sch_poly_wire([(27.94, 170.18), (27.94, 175.26), (91.44, 175.26)]))
    items.append(_sch_junction(27.94, 170.18))
    items.extend(_sch_poly_wire([(83.82, 177.80), (91.44, 177.80)]))
    items.append(_sch_label("+5V", 83.82, 177.80))

    # --- Block 4: Hall Sensor A3144 + Setup Button ---
    items.append(_sch_sym_inst("Connector:Conn_01x03", "J6", "HALL_A3144", "Connector_JST:JST_XH_B3B-XH-A_1x03_P2.50mm_Vertical", 248.92, 157.48, 0, ["1", "2", "3"], (248.92, 151.0), (248.92, 164.0)))
    items.append(_sch_sym_inst("Device:R", "R6", "10k", "Resistor_SMD:R_0805_2012Metric", 218.44, 149.86, 0, ["1", "2"], (213.5, 148.6), (213.5, 151.1)))
    items.append(_sch_sym_inst("Device:C", "C6", "10nF", "Capacitor_SMD:C_0805_2012Metric", 228.60, 167.64, 0, ["1", "2"], (231.8, 166.4), (231.8, 168.9)))

    items.extend(_sch_poly_wire([(218.44, 146.05), (218.44, 142.24), (238.76, 142.24), (238.76, 154.94), (243.84, 154.94)]))
    items.append(_sch_label("+3V3", 223.52, 142.24))
    items.extend(_sch_poly_wire([(203.20, 160.02), (243.84, 160.02)]))
    items.extend(_sch_poly_wire([(218.44, 153.67), (218.44, 160.02)]))
    items.append(_sch_junction(218.44, 160.02))
    items.extend(_sch_poly_wire([(228.60, 160.02), (228.60, 163.83)]))
    items.append(_sch_junction(228.60, 160.02))
    items.append(_sch_label("HALL_DO", 203.20, 160.02))
    items.extend(_sch_poly_wire([(228.60, 171.45), (228.60, 175.26), (238.76, 175.26), (238.76, 157.48), (243.84, 157.48)]))
    items.append(_sch_label("GND", 231.14, 175.26))

    # SW1 BOOT/Setup tactile switch
    items.append(_sch_sym_inst("Switch:SW_Push", "SW1", "SETUP_BOOT", "Button_Switch_THT:SW_PUSH_6mm", 154.94, 160.02, 0, ["1", "3"], (154.94, 155.5), (154.94, 164.5)))
    items.extend(_sch_poly_wire([(137.16, 160.02), (149.86, 160.02)]))
    items.append(_sch_label("BOOT_BTN", 137.16, 160.02))
    items.extend(_sch_poly_wire([(160.02, 160.02), (170.18, 160.02)]))
    items.append(_sch_label("GND", 170.18, 160.02))

    body = "\n".join(items)
    return f"""(kicad_sch
  (version 20231120)
  (generator "smartdoor_pcb_gen")
  (generator_version "1.0")
  (uuid "{next_uuid("sch_root")}")
  (paper "A3")
  (title_block
    (title "SmartDoor ESP32 Carrier Board Schematic")
    (date "2026-12-28")
    (rev "1.0")
    (comment 1 "ESP32 DevKit V1 (30-Pin), LCD1602 4-bit, Hall A3144, NPN Active Buzzer, Relay/Servo Header")
  )
{lib_symbols}
{body}
  (sheet_instances
    (path "/" (page "1"))
  )
)
"""


# ---------------------------------------------------------------------------
# KiCad 8 .kicad_pro, BOM, and CPL Emitters
# ---------------------------------------------------------------------------

def generate_kicad_pro() -> str:
    proj = {
        "board": {
            "design_settings": {
                "defaults": {
                    "board_outline_line_width": 0.15,
                    "copper_line_width": 0.30,
                    "silk_line_width": 0.15,
                },
                "rules": {
                    "min_clearance": 0.15,
                    "min_copper_edge_clearance": 0.5,
                    "min_hole_clearance": 0.25,
                    "min_hole_to_hole": 0.25,
                    "min_silk_clearance": 0.1,
                    "min_track_width": 0.15,
                    "min_via_annular_width": 0.15,
                    "min_via_diameter": 0.5,
                },
            }
        },
        "meta": {"filename": "smartdoor.kicad_pro", "version": 1},
        "net_settings": {
            "classes": [
                {
                    "clearance": 0.2,
                    "name": "Default",
                    "track_width": 0.3,
                    "via_diameter": 0.8,
                    "via_drill": 0.4,
                },
                {
                    "clearance": 0.25,
                    "name": "Power",
                    "track_width": 0.8,
                    "via_diameter": 0.9,
                    "via_drill": 0.45,
                },
            ],
            "netclass_assignments": {
                "+5V": "Power",
                "+3V3": "Power",
                "GND": "Power",
                "VBUS_IN": "Power",
                "VEXT_5V": "Power",
                "V5_OR": "Power",
            },
        },
        "schematic": {"meta": {"version": 1}},
    }
    return json.dumps(proj, indent=2) + "\n"


def write_bom_and_cpl(fps: list[FootprintSpec]) -> None:
    # Grouped BOM (JLCPCB-compatible)
    groups: dict[tuple[str, str, str, str], list[str]] = {}
    for fp in fps:
        if not fp.include_bom:
            continue
        key = (fp.value, fp.package, fp.lcsc, fp.description)
        groups.setdefault(key, []).append(fp.ref)

    with (PCB_DIR / "bom.csv").open("w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["Comment", "Designator", "Footprint", "Qty", "LCSC Part #", "Description"])
        for (val, pkg, lcsc, desc), refs in groups.items():
            w.writerow([val, ",".join(refs), pkg, len(refs), lcsc, desc])

    # Pick-and-Place CPL (JLCPCB format)
    with (PCB_DIR / "cpl.csv").open("w", newline="", encoding="utf-8") as f:
        w = csv.writer(f)
        w.writerow(["Designator", "Mid X", "Mid Y", "Layer", "Rotation"])
        for fp in fps:
            if not fp.include_bom:
                continue
            w.writerow([fp.ref, f"{fp.x:.2f}mm", f"{fp.y:.2f}mm", "top", f"{fp.rot:.0f}"])


def main() -> None:
    PCB_DIR.mkdir(parents=True, exist_ok=True)
    fps = build_footprints()
    fp_map = {fp.ref: fp for fp in fps}
    segs, vias = build_routing(fp_map)

    (PCB_DIR / "smartdoor.kicad_pro").write_text(generate_kicad_pro(), encoding="utf-8")
    (PCB_DIR / "smartdoor.kicad_sch").write_text(generate_kicad_sch(), encoding="utf-8")
    (PCB_DIR / "smartdoor.kicad_pcb").write_text(generate_kicad_pcb(fps, segs, vias), encoding="utf-8")
    write_bom_and_cpl(fps)

    print(f"Generated SmartDoor KiCad project in {PCB_DIR}:")
    print(f"  Footprints: {len(fps)} ({sum(1 for f in fps if f.include_bom)} BOM parts + {sum(1 for f in fps if not f.include_bom)} mounting holes)")
    print(f"  Nets:       {len(NET_NAMES) - 1}")
    print(f"  Segments:   {len(segs)}")
    print(f"  Vias:       {len(vias)}")


if __name__ == "__main__":
    main()
