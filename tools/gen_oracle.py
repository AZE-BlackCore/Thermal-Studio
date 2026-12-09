"""Generate frozen oracle cases from analytic hand calculations.

Run from the repository root:
    python tools/gen_oracle.py

Cases cover stackup homogenization, via mixing, uniform Robin balance,
mesh independence of the mean, 2R/Psi/single-R networks and radiation split.
"""

from __future__ import annotations

import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "tests" / "oracle"
SIGMA = 5.6703744e-8


def base_ir(case: str, power: float = 1.0, model: str = "2r", h: float = 20.0,
            radiation: str = "off", grid: float = 1.0, vias: int = 0) -> dict:
    thermal = {
        "model": model,
        "source": "oracle:hand-calc",
    }
    if model == "2r":
        thermal.update({"theta_jb": 10.0, "theta_jc": 15.0})
    elif model == "psi":
        thermal.update({"psi_jb": 5.0, "psi_jt": 1.0})
    else:
        thermal.update({"rth": 10.0})
    return {
        "schema": "thermal-ir/v1",
        "meta": {
            "case": case,
            "created": "2026-12-09T17:00:00+08:00",
            "source": {"eda": "oracle", "project": case},
        },
        "board": {
            "outline_mm": [[0, 0], [100, 0], [100, 80], [0, 80]],
            "thickness_mm": 1.6,
            "stackup": {
                "layers": [
                    {"name": "L1", "kind": "copper", "t_mm": 0.035, "coverage": 1.0},
                    {"name": "core", "kind": "dielectric", "t_mm": 1.53, "k_w_mk": 0.3},
                    {"name": "L4", "kind": "copper", "t_mm": 0.035, "coverage": 1.0},
                ]
            },
        },
        "vias": {"count": vias, "diameter_mm": 0.3 if vias else 0, "plating_um": 25 if vias else 0},
        "components": [
            {
                "ref": "R1",
                "footprint": "FULL_BOARD",
                "x_mm": 50,
                "z_mm": 40,
                "w_mm": 100,
                "d_mm": 80,
                "h_mm": 0.5,
                "power_w": power,
                "thermal": thermal,
                "t_limit_c": 125,
            }
        ],
        "boundary": {
            "ambient_c": 25,
            "h_top_w_m2k": h,
            "h_bottom_w_m2k": h,
            "h_correlation": "oracle:hand-calc",
            "emissivity": 0.9,
            "t_surround_c": 25,
            "radiation": radiation,
            "t_mean_c": 45 if radiation == "linearized" else None,
        },
        "solver": {
            "kind": "fd2d",
            "grid_mm": grid,
            "max_cells": 200000,
            "tol_rel": 0.00001,
            "max_iter": 20000,
            "balance_tol_pct": 0.5,
        },
        "assumptions": ["oracle case, full-board uniform source"],
    }


def expect(path: str, value: float, rel: float, abs_tol: float, reason: str) -> dict:
    return {"path": path, "value": value, "rel_tol": rel, "abs_tol": abs_tol, "reason": reason}


def write(case_id: str, ir: dict, checks: list[dict]) -> None:
    payload = {
        "id": case_id,
        "description": case_id.replace("-", " "),
        "ir": ir,
        "expect": checks,
    }
    (OUT / f"{case_id}.json").write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)

    # Hand calculations.
    k_in = (0.035 * 385.0 * 2 + 1.53 * 0.3) / 1.6
    k_z = 1.6 / (0.035 / 385.0 * 2 + 1.53 / 0.3)
    via_area = 100 * math.pi * (0.15 ** 2)
    frac = via_area / 8000.0
    k_z_via = frac * 385.0 + (1 - frac) * k_z
    area = 0.1 * 0.08
    t_uniform = 25.0 + 1.0 / (40.0 * area)
    h_rad = 4 * 0.9 * SIGMA * (318.15 ** 3)
    h_total_rad = 2 * 5.0 + 2 * h_rad
    t_radiation = 25.0 + 1.0 / (h_total_rad * area)
    rad_share = (2 * h_rad) / h_total_rad * 100

    write(
        "01-stackup",
        base_ir("oracle-stackup", power=0.1),
        [
            expect("physics.k_in_w_mk", k_in, 1e-9, 0, "parallel stackup formula"),
            expect("physics.k_z_eff_w_mk", k_z, 1e-9, 0, "series stackup formula"),
        ],
    )
    write(
        "02-via-fraction",
        base_ir("oracle-via", power=0.1, vias=100),
        [expect("physics.k_z_eff_w_mk", k_z_via, 1e-9, 0, "volume fraction via mixing")],
    )
    write(
        "03-uniform-convection",
        base_ir("oracle-uniform", power=1.0),
        [
            expect("summary.t_mean_c", t_uniform, 0.005, 0, "Q/(hA) zero-dimensional balance"),
            expect("energy.balance_pct", 0.0, 0, 0.01, "inflow equals outflow"),
        ],
    )
    write(
        "04-mesh-coarse",
        base_ir("oracle-mesh-coarse", power=1.0, grid=2.0),
        [expect("summary.t_mean_c", t_uniform, 0.005, 0, "mean is mesh-independent for uniform source")],
    )
    write(
        "05-2r-network",
        base_ir("oracle-2r", power=1.0),
        [expect("components.R1.t_junction_c", t_uniform + 15.0, 1e-9, 0, "Tb + P*max(theta_JB,theta_JC)")],
    )
    write(
        "06-psi-network",
        base_ir("oracle-psi", power=1.0, model="psi"),
        [expect("components.R1.t_junction_c", t_uniform + 5.0, 1e-9, 0, "Tb + P*psi_JB")],
    )
    write(
        "07-single-r",
        base_ir("oracle-single-r", power=1.0, model="single_r"),
        [expect("components.R1.t_junction_c", t_uniform + 10.0, 1e-9, 0, "Tb + P*Rth")],
    )
    write(
        "08-radiation-share",
        base_ir("oracle-radiation", power=1.0, h=5.0, radiation="linearized"),
        [
            expect("summary.t_mean_c", t_radiation, 0.01, 0, "linearized h_r + convection"),
            expect("energy.radiation_share_pct", rad_share, 0.01, 0, "2*h_r / h_total"),
        ],
    )
    write(
        "09-energy-balance",
        base_ir("oracle-energy", power=3.0),
        [expect("energy.balance_pct", 0.0, 0, 0.01, "3W inflow equals outflow")],
    )


if __name__ == "__main__":
    main()
