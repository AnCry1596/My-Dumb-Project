"""Independent KiCad 8 PCB & Schematic DRC, Netlist Connectivity & Visual Audit.

Re-parses pcb/smartdoor.kicad_pcb and pcb/smartdoor.kicad_sch using kiutils,
verifies 100% electrical connectivity (0 unrouted nets), checks exact shapely
copper-to-copper clearances on F.Cu & B.Cu, RF keepout compliance, edge clearance,
courtyard collisions, and schematic-to-PCB component parity, and renders a crisp
top/bottom inspection image to pcb/renders/pcb_inspection.png.
"""

from __future__ import annotations

import json
import math
import sys
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.patches import Circle, Polygon as MplPolygon, Rectangle
import networkx as nx
from shapely.geometry import LineString, Point, Polygon, box
from shapely.affinity import rotate as shp_rotate
from kiutils.board import Board
from kiutils.schematic import Schematic

PCB_DIR = Path(__file__).resolve().parent.parent
PCB_PATH = PCB_DIR / "smartdoor.kicad_pcb"
SCH_PATH = PCB_DIR / "smartdoor.kicad_sch"
RENDER_DIR = PCB_DIR / "renders"

MIN_CLEARANCE_MM = 0.15
MIN_EDGE_CLEARANCE_MM = 0.45
BOARD_W = 90.0
BOARD_H = 70.0
RF_KEEPOUT = box(66.0, 22.5, 89.2, 52.5)


def pad_world_xy(fp, pad) -> tuple[float, float]:
    fx = fp.position.X
    fy = fp.position.Y
    frot = fp.position.angle or 0.0
    rad = math.radians(-frot)
    px = pad.position.X
    py = pad.position.Y
    wx = fx + px * math.cos(rad) - py * math.sin(rad)
    wy = fy + px * math.sin(rad) + py * math.cos(rad)
    return (wx, wy)


def pad_geometry(fp, pad):
    wx, wy = pad_world_xy(fp, pad)
    w = pad.size.X
    h = pad.size.Y
    angle = pad.position.angle or 0.0
    if pad.shape == "circle":
        return Point(wx, wy).buffer(max(w, h) / 2.0, resolution=16)
    g = box(wx - w / 2.0, wy - h / 2.0, wx + w / 2.0, wy + h / 2.0)
    if abs(angle) > 1e-3:
        g = shp_rotate(g, -angle, origin=(wx, wy))
    return g


def pad_layers(pad) -> list[str]:
    layers = set(pad.layers or [])
    if "*.Cu" in layers:
        return ["F.Cu", "B.Cu"]
    out = []
    if "F.Cu" in layers:
        out.append("F.Cu")
    if "B.Cu" in layers:
        out.append("B.Cu")
    return out


def footprint_courtyard_poly(fp):
    fx = fp.position.X
    fy = fp.position.Y
    frot = fp.position.angle or 0.0
    for item in fp.graphicItems:
        if getattr(item, "layer", "") == "F.CrtYd" and hasattr(item, "start") and hasattr(item, "end"):
            x1, y1 = item.start.X, item.start.Y
            x2, y2 = item.end.X, item.end.Y
            g = box(min(x1, x2) + fx, min(y1, y2) + fy, max(x1, x2) + fx, max(y1, y2) + fy)
            if abs(frot) > 1e-3:
                g = shp_rotate(g, -frot, origin=(fx, fy))
            return g
    return None


def run_audit() -> dict:
    board = Board.from_file(str(PCB_PATH))
    sch = Schematic.from_file(str(SCH_PATH))

    # 1. Schematic vs PCB BOM reference parity
    sch_refs = sorted(
        s.properties[0].value
        for s in sch.schematicSymbols
        if s.properties and s.properties[0].key == "Reference" and not s.properties[0].value.startswith("#")
    )
    pcb_refs = sorted(
        fp.properties.get("Reference", "")
        for fp in board.footprints
        if not fp.properties.get("Reference", "").startswith("H")
    )
    parity_missing_in_pcb = sorted(set(sch_refs) - set(pcb_refs))
    parity_missing_in_sch = sorted(set(pcb_refs) - set(sch_refs))

    # Collect copper items per layer: list of (net_name, label, shapely_geom, kind)
    copper_by_layer: dict[str, list[tuple[str, str, object, str]]] = {"F.Cu": [], "B.Cu": []}
    # Per-net graph nodes: (layer, geom, label)
    net_items: dict[str, list[tuple[str, object, str]]] = {}

    courtyards: list[tuple[str, Polygon]] = []

    for fp in board.footprints:
        ref = fp.properties.get("Reference", "?")
        cy = footprint_courtyard_poly(fp)
        if cy is not None:
            courtyards.append((ref, cy))
        for pad in fp.pads:
            net_name = pad.net.name if pad.net else ""
            if pad.type == "np_thru_hole":
                continue
            geom = pad_geometry(fp, pad)
            layers = pad_layers(pad)
            for lyr in layers:
                copper_by_layer[lyr].append((net_name, f"{ref}.{pad.number}", geom, "pad"))
                if net_name:
                    net_items.setdefault(net_name, []).append((lyr, geom, f"{ref}.{pad.number}"))
            # THT pads electrically bridge F.Cu and B.Cu
            if len(layers) == 2 and net_name:
                net_items.setdefault(net_name, []).append(("BOTH", geom, f"{ref}.{pad.number}#tht"))

    rf_violations: list[str] = []
    for idx, item in enumerate(board.traceItems):
        cls_name = type(item).__name__
        if cls_name == "Segment":
            net_name = board.nets[item.net].name if item.net < len(board.nets) else ""
            line = LineString([(item.start.X, item.start.Y), (item.end.X, item.end.Y)])
            geom = line.buffer(item.width / 2.0, cap_style=1, resolution=8)
            copper_by_layer[item.layer].append((net_name, f"seg#{idx}", geom, "seg"))
            if net_name:
                net_items.setdefault(net_name, []).append((item.layer, geom, f"seg#{idx}"))
            if geom.intersects(RF_KEEPOUT):
                rf_violations.append(f"Segment {idx} ({net_name} on {item.layer}) enters RF antenna keepout")
        elif cls_name == "Via":
            net_name = board.nets[item.net].name if item.net < len(board.nets) else ""
            geom = Point(item.position.X, item.position.Y).buffer(item.size / 2.0, resolution=16)
            for lyr in ("F.Cu", "B.Cu"):
                copper_by_layer[lyr].append((net_name, f"via#{idx}", geom, "via"))
                if net_name:
                    net_items.setdefault(net_name, []).append((lyr, geom, f"via#{idx}"))
            if net_name:
                net_items.setdefault(net_name, []).append(("BOTH", geom, f"via#{idx}#thru"))
            if geom.intersects(RF_KEEPOUT):
                rf_violations.append(f"Via {idx} ({net_name}) enters RF antenna keepout")

    # Add B.Cu GND copper zone to connectivity graph (not clearance vs non-GND since KiCad auto-clears zones)
    gnd_zone_polys: list[Polygon] = []
    for z in board.zones:
        z_layers = list(getattr(z, "layers", []) or [])
        if z.netName == "GND" and "B.Cu" in z_layers:
            for poly in z.polygons:
                pts = [(pt.X, pt.Y) for pt in poly.coordinates]
                p = Polygon(pts)
                gnd_zone_polys.append(p)
                net_items.setdefault("GND", []).append(("B.Cu", p, "GND_ZONE_B"))
                # Check RF keepout exclusion (zone boundary may touch keepout edge at 0 area overlap)
                overlap_area = p.intersection(RF_KEEPOUT).area
                if overlap_area > 0.05:
                    rf_violations.append(f"GND B.Cu zone overlaps RF keepout by {overlap_area:.2f} mm^2")

    # 2. Connectivity audit (per net)
    unrouted_nets: dict[str, list[list[str]]] = {}
    for net_name, items in sorted(net_items.items()):
        G = nx.Graph()
        for i, (_, _, lbl) in enumerate(items):
            G.add_node(i, label=lbl)
        # Connect same-layer touching/overlapping items (with 0.02 mm snap tolerance)
        for i in range(len(items)):
            li, gi, _ = items[i]
            for j in range(i + 1, len(items)):
                lj, gj, _ = items[j]
                if li == lj or li == "BOTH" or lj == "BOTH":
                    if gi.distance(gj) <= 0.02:
                        G.add_edge(i, j)
        comps = list(nx.connected_components(G))
        if len(comps) > 1:
            comp_labels = []
            for c in comps:
                pads_in_c = sorted(items[idx][2] for idx in c if not items[idx][2].startswith(("seg#", "via#")) and "#tht" not in items[idx][2])
                if pads_in_c:
                    comp_labels.append(pads_in_c)
            if len(comp_labels) > 1:
                unrouted_nets[net_name] = comp_labels

    # 3. Copper-to-copper clearance DRC on F.Cu and B.Cu
    shorts: list[dict] = []
    clearance_violations: list[dict] = []
    min_clearance_seen = 999.0
    min_clearance_pair = ""

    for lyr in ("F.Cu", "B.Cu"):
        objs = copper_by_layer[lyr]
        for i in range(len(objs)):
            n1, l1, g1, k1 = objs[i]
            for j in range(i + 1, len(objs)):
                n2, l2, g2, k2 = objs[j]
                # Same net -> allowed
                if n1 and n1 == n2:
                    continue
                # Same footprint adjacent NC/unconnected pads on standard 2.54mm headers are fine if >= 0.15mm
                d = g1.distance(g2)
                if d < min_clearance_seen:
                    min_clearance_seen = d
                    min_clearance_pair = f"{lyr}: {l1}({n1 or 'NC'}) <-> {l2}({n2 or 'NC'})"
                if d <= 0.001:
                    shorts.append({"layer": lyr, "a": f"{l1}({n1 or 'NC'})", "b": f"{l2}({n2 or 'NC'})", "dist_mm": round(d, 4)})
                elif d < MIN_CLEARANCE_MM:
                    clearance_violations.append({"layer": lyr, "a": f"{l1}({n1 or 'NC'})", "b": f"{l2}({n2 or 'NC'})", "dist_mm": round(d, 4)})

    # 4. Edge-cut copper clearance
    board_poly = box(0.0, 0.0, BOARD_W, BOARD_H)
    edge_violations: list[dict] = []
    for lyr in ("F.Cu", "B.Cu"):
        for net_name, lbl, geom, kind in copper_by_layer[lyr]:
            if not board_poly.contains(geom):
                edge_violations.append({"layer": lyr, "item": lbl, "net": net_name, "issue": "outside board"})
            else:
                d_edge = geom.distance(board_poly.boundary)
                if d_edge < MIN_EDGE_CLEARANCE_MM:
                    edge_violations.append({"layer": lyr, "item": lbl, "net": net_name, "dist_mm": round(d_edge, 4)})

    # 5. Courtyard collision check
    courtyard_overlaps: list[dict] = []
    for i in range(len(courtyards)):
        r1, p1 = courtyards[i]
        for j in range(i + 1, len(courtyards)):
            r2, p2 = courtyards[j]
            inter = p1.intersection(p2)
            if inter.area > 0.1:
                courtyard_overlaps.append({"a": r1, "b": r2, "area_mm2": round(inter.area, 3)})

    # 6. Render crisp top & bottom inspection PNG
    render_board_png(board, copper_by_layer, gnd_zone_polys)

    report = {
        "pcb_file": str(PCB_PATH),
        "sch_file": str(SCH_PATH),
        "board_mm": [BOARD_W, BOARD_H],
        "footprints_total": len(board.footprints),
        "bom_parts_pcb": len(pcb_refs),
        "bom_parts_sch": len(sch_refs),
        "parity_missing_in_pcb": parity_missing_in_pcb,
        "parity_missing_in_sch": parity_missing_in_sch,
        "nets_checked": len(net_items),
        "unrouted_nets": unrouted_nets,
        "shorts_count": len(shorts),
        "shorts": shorts[:20],
        "clearance_violations_count": len(clearance_violations),
        "clearance_violations": clearance_violations[:20],
        "min_copper_clearance_mm": round(min_clearance_seen, 4),
        "min_clearance_pair": min_clearance_pair,
        "edge_violations_count": len(edge_violations),
        "edge_violations": edge_violations[:20],
        "rf_keepout_violations": rf_violations,
        "courtyard_overlaps_count": len(courtyard_overlaps),
        "courtyard_overlaps": courtyard_overlaps[:20],
        "drc_passed": (
            not parity_missing_in_pcb
            and not parity_missing_in_sch
            and not unrouted_nets
            and not shorts
            and not clearance_violations
            and not edge_violations
            and not rf_violations
            and not courtyard_overlaps
        ),
    }

    (PCB_DIR / "drc_audit_report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return report


def render_board_png(board: Board, copper_by_layer, gnd_zone_polys) -> None:
    RENDER_DIR.mkdir(parents=True, exist_ok=True)
    fig, axes = plt.subplots(1, 2, figsize=(16, 7), dpi=160)
    fig.patch.set_facecolor("#111318")

    titles = ["Top View (F.Cu + Silkscreen + Components)", "Bottom View (B.Cu + GND Plane + Vias)"]
    for ax, title, is_top in zip(axes, titles, [True, False]):
        ax.set_facecolor("#111318")
        ax.set_xlim(-3, BOARD_W + 3)
        ax.set_ylim(BOARD_H + 3, -3)  # KiCad +Y down
        ax.set_aspect("equal")
        ax.set_title(title, color="#f4f4f5", fontsize=12, fontweight="bold", pad=10)
        ax.tick_params(colors="#a1a1aa", labelsize=8)
        for sp in ax.spines.values():
            sp.set_color("#27272a")

        # PCB substrate
        ax.add_patch(Rectangle((0, 0), BOARD_W, BOARD_H, facecolor="#0d4a2b" if is_top else "#0a3a22", edgecolor="#eab308", lw=1.6, zorder=1))

        # RF Keepout shading
        ax.add_patch(Rectangle((66.0, 22.5), 23.0, 30.0, facecolor="#7c2d12", alpha=0.35, edgecolor="#f97316", ls="--", lw=1.2, zorder=2))
        ax.text(77.5, 37.5, "RF ANTENNA\nKEEPOUT", color="#fdba74", fontsize=7.5, ha="center", va="center", rotation=90, zorder=8)

        # Bottom GND copper plane
        if not is_top:
            for poly in gnd_zone_polys:
                coords = list(poly.exterior.coords)
                ax.add_patch(MplPolygon(coords, closed=True, facecolor="#1d4ed8", alpha=0.28, edgecolor="#60a5fa", lw=0.8, zorder=2))

        # Draw traces
        target_layer = "F.Cu" if is_top else "B.Cu"
        other_layer = "B.Cu" if is_top else "F.Cu"
        for item in board.traceItems:
            cls = type(item).__name__
            if cls == "Segment":
                if item.layer == other_layer:
                    ax.plot([item.start.X, item.end.X], [item.start.Y, item.end.Y], color="#60a5fa" if is_top else "#ef4444", alpha=0.22, lw=max(0.8, item.width * 3.2), solid_capstyle="round", zorder=3)
                elif item.layer == target_layer:
                    ax.plot([item.start.X, item.end.X], [item.start.Y, item.end.Y], color="#ef4444" if is_top else "#3b82f6", alpha=0.92, lw=max(1.0, item.width * 3.5), solid_capstyle="round", zorder=5)
            elif cls == "Via":
                ax.add_patch(Circle((item.position.X, item.position.Y), item.size / 2.0, facecolor="#eab308", edgecolor="#18181b", lw=0.4, zorder=6))
                ax.add_patch(Circle((item.position.X, item.position.Y), item.drill / 2.0, facecolor="#111318", zorder=7))

        # Draw footprints, pads, silkscreen
        for fp in board.footprints:
            ref = fp.properties.get("Reference", "")
            fx, fy = fp.position.X, fp.position.Y
            frot = fp.position.angle or 0.0

            if is_top:
                cy = footprint_courtyard_poly(fp)
                if cy is not None:
                    xs, ys = cy.exterior.xy
                    ax.plot(xs, ys, color="#e4e4e7", alpha=0.55, lw=0.7, zorder=4)
                ax.text(fx, fy - 1.2 if ref != "U1" else fy + 12.5, ref, color="#ffffff", fontsize=6.5, ha="center", va="center", fontweight="bold", zorder=9)

            for pad in fp.pads:
                wx, wy = pad_world_xy(fp, pad)
                if pad.type == "np_thru_hole":
                    ax.add_patch(Circle((wx, wy), pad.size.X / 2.0, facecolor="#111318", edgecolor="#eab308", lw=1.0, zorder=7))
                    continue
                layers = pad_layers(pad)
                if target_layer in layers:
                    color = "#f59e0b" if pad.type == "thru_hole" else "#fbbf24"
                    g = pad_geometry(fp, pad)
                    xs, ys = g.exterior.xy
                    ax.add_patch(MplPolygon(list(zip(xs, ys)), closed=True, facecolor=color, edgecolor="#18181b", lw=0.35, zorder=6))
                    if pad.drill and getattr(pad.drill, "diameter", None):
                        ax.add_patch(Circle((wx, wy), pad.drill.diameter / 2.0, facecolor="#111318", zorder=7))

    plt.tight_layout()
    out_png = RENDER_DIR / "pcb_inspection.png"
    fig.savefig(out_png, facecolor=fig.get_facecolor())
    plt.close(fig)


if __name__ == "__main__":
    result = run_audit()
    print(json.dumps(result, indent=2))
    sys.exit(0 if result["drc_passed"] else 1)
