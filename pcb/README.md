# SmartDoor Carrier PCB (`90 × 70 mm`, 2-Layer)

Complete KiCad 8 schematic, routed 2-layer PCB, BOM, Pick-and-Place CPL, and populated 3D STEP model for the SmartDoor ESP32 door-alarm controller, matching `esp32/esp32.ino` and `report/figures/fig06_hardware_schematic.png`.

## Key Hardware Features

- **Controller**: Plug-in **ESP32 DevKit V1 (30-pin)** dual 1×15 female socket (`25.4 mm` row pitch), oriented horizontally with the micro-USB accessible on the left and a dedicated **RF Antenna Keepout** (`X = 66..89 mm, Y = 22.5..52.5 mm`, copper-free on both `F.Cu` and `B.Cu`) on the right.
- **5 V Power & Protection**:
  - **USB-C 6-pin (`J4`)** with mandatory `5.1 kΩ` CC1/CC2 pull-downs (`R1`, `R2`) for USB-C PD compatibility
  - **2-pin 5.08 mm Screw Terminal (`J5`)** for external 5 V DC power supply
  - Dual **SS34** Schottky OR-ing / reverse-polarity diodes (`D1`, `D2`) + **1.0 A PTC** resettable polyfuse (`F1`) + `100 µF` bulk (`C1`) and `100 nF` (`C2`) decoupling
  - `+3V3` rail decoupling (`C3 = 10 µF`, `C4 = 100 nF`) and green power LED (`D3`, `R3`)
- **LCD 1602 (4-Bit Parallel)**:
  - 1×16 2.54 mm header (`J1`) wired monotonically to `GPIO13 (RS)`, `GPIO12 (E)`, `GPIO14 (D4)`, `GPIO27 (D5)`, `GPIO26 (D6)`, `GPIO25 (D7)` with zero crossovers
  - **10 kΩ Bourns 3362P contrast trimmer (`RV1`)** on `V0`, `100 Ω` backlight limiter (`R5`), `100 nF` VDD decoupling (`C5`)
  - **Boot Strapping Safety**: `10 kΩ` pull-down (`R4`) on `GPIO12` (`MTDI`) prevents accidental 1.8 V flash boot mode
- **Hall Sensor A3144 (`J6`)**: 3-pin **JST-XH** shrouded connector (`+3V3`, `GND`, `GPIO4`), external `10 kΩ` pull-up (`R6`), and `10 nF` EMI filter cap (`C6`) for long door-frame cables
- **Active Buzzer Driver (`GPIO15`)**: **S8050 NPN (`Q1`)** low-side switch (`R7 = 1 kΩ` base, `R8 = 10 kΩ` boot-silent pull-down) driving a **12 mm 5 V active buzzer (`BZ1`)** with `1N4148W` flyback diode (`D4`)
- **Lock Indicator & Actuator Expansion (`GPIO2`)**: Red indicator LED (`D5`, `R9 = 220 Ω`) plus 3-pin `RELAY_SERVO` header (`J7`: `SIG`, `+5V`, `GND`)
- **External Setup Button (`GPIO0`)**: 6×6 mm tactile switch (`SW1`) for triggering `SmartDoor-Setup` (hold 3 s on boot)
- **Mechanics**: `90 × 70 × 1.6 mm` FR-4, 2 mm rounded corners, 4 × M3 (`3.2 mm`) mounting holes at `(4.5, 4.5)`, `(85.5, 4.5)`, `(4.5, 65.5)`, `(85.5, 65.5)`

## Files

| File | Description |
| --- | --- |
| `smartdoor.kicad_pro` | KiCad 8 project with JLCPCB 2-layer rules & Power/Default netclasses |
| `smartdoor.kicad_sch` | Self-contained KiCad 8 schematic with orthogonal bus wiring |
| `smartdoor.kicad_pcb` | Routed 2-layer PCB (`0.80 mm` power / `0.30 mm` signal, solid `B.Cu` GND plane) |
| `smartdoor_3d.step` | Color-preserved 42-solid 3D B-Rep PCB assembly (`90 × 70 × 14.9 mm`) |
| `bom.csv` / `cpl.csv` | JLCPCB-ready Bill of Materials (with LCSC part #) & Pick-and-Place centroids |
| `drc_audit_report.json` | Automated `kiutils` + `shapely` + `networkx` DRC & netlist verification report |
| `renders/pcb_inspection.png` | Top/Bottom copper & silkscreen inspection render |
| `scripts/generate_smartdoor_pcb.py` | Reproducible parametric KiCad schematic & PCB generator |
| `scripts/verify_pcb.py` | Independent geometric DRC, connectivity, courtyard, and parity verifier |
| `scripts/generate_smartdoor_3d.py` | Parametric Build123d 3D STEP PCB generator |

## Manufacturing Export (Optional KiCad CLI)

Install KiCad 8/9 (`winget install KiCad.KiCad`) to run native `kicad-cli` DRC and export Gerbers/drill files for JLCPCB or PCBWay:

```powershell
kicad-cli pcb drc --refill-zones --schematic-parity pcb/smartdoor.kicad_pcb
kicad-cli pcb export gerbers -o pcb/gerbers pcb/smartdoor.kicad_pcb
kicad-cli pcb export drill -o pcb/gerbers pcb/smartdoor.kicad_pcb
```
