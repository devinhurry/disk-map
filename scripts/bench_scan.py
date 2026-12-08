#!/usr/bin/env python3
"""Reproducible macOS disk-scanning benchmark for Disk Map.

Compares four approaches on the exact same directory tree with interleaved warm runs:
  1. Python os.scandir + lstat (single-threaded, same-device, hardlink dedup)
  2. macOS `du -skx` (C single-threaded fts/lstat, same-device)
  3. `disk-map` full scan (Rust multi-threaded `getattrlistbulk`, no cache)
  4. `disk-map` incremental refresh (binary snapshot + macOS `FSEvents` delta)
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import stat
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def python_scandir_walk(root: Path) -> tuple[int, int, int, int]:
    """Single-threaded metadata walk matching disk-map semantics."""
    canonical = root.resolve()
    root_stat = os.lstat(canonical)
    root_dev = root_stat.st_dev
    hardlinks: set[tuple[int, int]] = set()
    total_bytes = 0
    dir_count = 0
    file_count = 0
    errors = 0

    stack = [str(canonical)]
    while stack:
        current = stack.pop()
        dir_count += 1
        try:
            with os.scandir(current) as it:
                for entry in it:
                    try:
                        st = entry.stat(follow_symlinks=False)
                    except OSError:
                        errors += 1
                        continue
                    if st.st_dev != root_dev:
                        continue
                    mode = st.st_mode
                    if stat.S_ISLNK(mode):
                        continue
                    if stat.S_ISDIR(mode):
                        stack.append(entry.path)
                    elif stat.S_ISREG(mode):
                        file_count += 1
                        if st.st_nlink > 1:
                            key = (st.st_dev, st.st_ino)
                            if key in hardlinks:
                                continue
                            hardlinks.add(key)
                        total_bytes += st.st_blocks * 512
        except OSError:
            errors += 1
    return total_bytes, dir_count, file_count, errors


def run_du(root: Path) -> tuple[float, int, int]:
    t0 = time.perf_counter()
    proc = subprocess.run(
        ["du", "-skx", str(root)],
        capture_output=True,
        text=True,
        check=False,
    )
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    errors = 0 if proc.returncode == 0 else max(1, len(proc.stderr.splitlines()))
    kib = int(proc.stdout.strip().split()[0]) if proc.stdout.strip() else 0
    return elapsed_ms, kib * 1024, errors


def run_python_walk(root: Path) -> tuple[float, int, int, int, int]:
    t0 = time.perf_counter()
    total_bytes, dirs, files, errors = python_scandir_walk(root)
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return elapsed_ms, total_bytes, dirs, files, errors


def run_disk_map(
    binary: Path, root: Path, extra_args: list[str], env: dict[str, str]
) -> tuple[float, int, int, int, int]:
    t0 = time.perf_counter()
    proc = subprocess.run(
        [str(binary), "scan", str(root), "--format", "json", *extra_args],
        capture_output=True,
        text=True,
        env=env,
        check=True,
    )
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    payload = json.loads(proc.stdout)
    return (
        elapsed_ms,
        int(payload["current_allocated_bytes"]),
        int(payload["total_dirs"]),
        int(payload["total_files"]),
        int(payload["error_count"]),
    )


def fmt_ms(ms: float) -> str:
    if ms >= 1000:
        return f"{ms / 1000:.2f} s"
    return f"{ms:.1f} ms"


def fmt_gb(b: int) -> str:
    return f"{b / 1_000_000_000:.2f} GB"


def host_info() -> str:
    cpu = platform.processor() or "unknown"
    try:
        cpu = subprocess.check_output(
            ["sysctl", "-n", "machdep.cpu.brand_string"], text=True
        ).strip()
    except OSError:
        pass
    ncpu = os.cpu_count() or 0
    mac_ver = platform.mac_ver()[0] or platform.platform()
    return f"{cpu} ({ncpu} cores), macOS {mac_ver}"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", type=Path, help="Directory to benchmark (read-only)")
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(__file__).resolve().parent.parent / "target" / "release" / "disk-map",
        help="Path to release disk-map CLI binary",
    )
    parser.add_argument("--runs", type=int, default=5, help="Interleaved measured rounds per method")
    args = parser.parse_args()

    target = args.target.expanduser().resolve()
    if not target.is_dir():
        print(f"Target directory not found: {target}", file=sys.stderr)
        return 1
    if not args.binary.is_file():
        print(
            f"Release binary not found: {args.binary}\nRun: cargo build --release -p disk-map-cli",
            file=sys.stderr,
        )
        return 1

    # Isolated HOME cache dir so incremental benchmark never pollutes user cache.
    with tempfile.TemporaryDirectory(prefix="disk-map-bench-") as tmp_home:
        env = {**os.environ, "HOME": tmp_home}

        # Warmup pass (also seeds binary snapshot for incremental runs).
        _, ref_bytes, ref_dirs, ref_files, ref_errs = run_disk_map(
            args.binary, target, ["--full"], env
        )

        samples: dict[str, list[float]] = {
            "python_scandir": [],
            "du_skx": [],
            "disk_map_full": [],
            "disk_map_incremental": [],
        }
        last_bytes: dict[str, int] = {}
        error_totals: dict[str, int] = {k: 0 for k in samples}

        for r in range(args.runs):
            # Interleave order each round to avoid cache/thermal bias.
            ms_py, b_py, _, _, e_py = run_python_walk(target)
            samples["python_scandir"].append(ms_py)
            last_bytes["python_scandir"] = b_py
            error_totals["python_scandir"] += e_py

            ms_du, b_du, e_du = run_du(target)
            samples["du_skx"].append(ms_du)
            last_bytes["du_skx"] = b_du
            error_totals["du_skx"] += e_du

            ms_full, b_full, _, _, e_full = run_disk_map(
                args.binary, target, ["--full", "--no-cache"], env
            )
            samples["disk_map_full"].append(ms_full)
            last_bytes["disk_map_full"] = b_full
            error_totals["disk_map_full"] += e_full

            ms_inc, b_inc, _, _, e_inc = run_disk_map(args.binary, target, [], env)
            samples["disk_map_incremental"].append(ms_inc)
            last_bytes["disk_map_incremental"] = b_inc
            error_totals["disk_map_incremental"] += e_inc

            print(
                f"round {r + 1}/{args.runs}: "
                f"py={fmt_ms(ms_py)} | du={fmt_ms(ms_du)} | "
                f"full={fmt_ms(ms_full)} | inc={fmt_ms(ms_inc)}",
                file=sys.stderr,
            )

    py_med = statistics.median(samples["python_scandir"])
    labels = [
        ("python_scandir", "Python `os.scandir` + `lstat` (1 thread)"),
        ("du_skx", "macOS `du -skx` (C `fts`/`lstat`, 1 thread)"),
        ("disk_map_full", "Disk Map full (`getattrlistbulk`, multi-thread)"),
        ("disk_map_incremental", "Disk Map incremental (snapshot + `FSEvents`)"),
    ]

    print(f"Host: {host_info()}")
    print(f"Dataset: {ref_dirs:,} dirs, {ref_files:,} files, {fmt_gb(ref_bytes)} (errors={ref_errs})")
    print(f"Runs: {args.runs} interleaved warm rounds (wall-clock including process startup)")
    print()
    print("| Method | Median | Range (min - max) | vs Python | Reported Size | Errors |")
    print("|---|---:|---:|---:|---:|---:|")
    for key, label in labels:
        vals = samples[key]
        med = statistics.median(vals)
        lo, hi = min(vals), max(vals)
        speedup = py_med / med if med > 0 else 0.0
        print(
            f"| {label} | {fmt_ms(med)} | {fmt_ms(lo)} - {fmt_ms(hi)} | "
            f"{speedup:.1f}x | {fmt_gb(last_bytes[key])} | {error_totals[key]} |"
        )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
