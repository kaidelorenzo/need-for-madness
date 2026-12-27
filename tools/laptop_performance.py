#!/usr/bin/env python3
"""Run and compare offline release replays on the active display."""
import argparse
from collections import defaultdict
from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory

AC_ONLINE = Path("/sys/class/power_supply/ACAD/online")
PHASES = {
    "menu-ready": "menu",
    "settings-open": "settings",
    "select-off": "settings",
    "select-2x": "settings",
    "apply-2x": "apply-2x",
    "menu-2x": "menu",
    "settings-reopen": "settings",
    "select-4x": "settings",
    "apply-4x": "apply-4x",
    "menu-4x": "menu",
    "single-player": "browse",
    "tracks": "browse",
    "cars": "browse",
    "launch": "launch",
    "countdown": "countdown",
    "driving": "driving",
    "pause": "pause-entry",
    "pause-idle": "paused",
    "resume": "resume",
    "pause-again": "pause-entry",
    "return": "return",
    "returned": "menu-returned",
    "hdr-open": "settings",
    "hdr-disable": "settings",
    "apply-sdr": "apply-sdr",
    "menu-sdr": "menu-sdr",
    "hdr-reopen": "settings",
    "hdr-enable": "settings",
    "apply-hdr": "apply-hdr",
    "menu-hdr": "menu-hdr",
}
SAMPLES = ("main_ms", "readiness_ms", "surface_ms", "gpu_ms")


def summarize(values, seconds, budget):
    values.sort()
    return {
        "samples": len(values),
        "samples_per_second": len(values) / seconds,
        "p99_9_ms": values[math.ceil(0.999 * len(values)) - 1],
        "peak_ms": values[-1],
        "over_budget": sum(value > budget for value in values),
        "sampled_work_ms_per_second": sum(values) / seconds,
    }


def measurements(log, began):
    markers = []
    samples = []
    adapter = None
    display = None
    for line in log.splitlines():
        if "AdapterInfo" in line:
            match = re.search(r'name: "([^"]+)"', line)
            if match:
                adapter = match.group(1)
        if " nfm_perf:" not in line:
            continue
        when = datetime.fromisoformat(line.split()[0].replace("Z", "+00:00")).timestamp()
        fields = dict(re.findall(r'(\w+)=("[^"]*"|\S+)', line))
        if "refresh_millihertz" in fields:
            detected = {
                "width": int(fields["width"]),
                "height": int(fields["height"]),
                "scale": float(fields["scale"]),
                "refresh_millihertz": int(fields["refresh_millihertz"]),
            }
            if display is not None and display != detected:
                raise ValueError("Display changed during replay")
            display = detected
        if "marker" in fields:
            markers.append((when, fields["marker"].strip('"')))
            continue
        if fields.get("focused") == "false" and markers:
            raise ValueError("Game lost focus during the replay")
        for key in SAMPLES:
            if key in fields:
                age = float(fields.get("sample_age_ms", 0))
                samples.append((when - age / 1000, key, float(fields[key])))

    if adapter is None:
        raise ValueError("Missing graphics adapter")
    if not display or min(display.values()) <= 0:
        raise ValueError("Missing or invalid display measurements")
    budget = 1_000_000 / display["refresh_millihertz"]
    if not markers or markers[0][1] != "menu-ready" or markers[-1][1] != "complete":
        raise ValueError("Replay did not complete")
    phases = defaultdict(lambda: defaultdict(list))
    durations = defaultdict(float)
    for (start, marker), (end, _) in zip(markers, markers[1:]):
        if marker not in PHASES:
            continue
        phase = PHASES[marker]
        # Keep the original phase through rapid button presses.
        durations[phase] += end - start
        for when, key, value in samples:
            if start <= when < end:
                phases[phase][key].append(value)
    required = {
        "menu", "settings", "launch", "countdown", "driving", "paused",
        "menu-returned", "menu-sdr", "menu-hdr",
    }
    if not required.issubset(phases):
        raise ValueError(f"Missing samples for {sorted(required - phases.keys())}")
    for phase in required:
        if not set(SAMPLES).issubset(phases[phase]):
            raise ValueError(f"Missing timing streams in {phase}")
    marker_times = {marker: when for when, marker in markers}
    resume = marker_times["resume"]
    next_update = min(when for when, key, _ in samples if key == "main_ms" and when >= resume)
    return {
        "adapter": adapter,
        "display": display,
        "menu_ready_ms": (markers[0][0] - began) * 1000,
        "resume_to_update_ms": (next_update - resume) * 1000,
        "return_to_menu_ms": (marker_times["returned"] - marker_times["return"]) * 1000,
        "phases": {
            phase: {
                key: summarize(values, durations[phase], budget)
                for key, values in streams.items()
            } for phase, streams in phases.items()
        },
    }


def replay(binary, stage, report_dir, cache, cold):
    log = report_dir / f"stage-{stage}.log"
    with TemporaryDirectory(prefix="nfm-performance-") as root:
        root = Path(root)
        data = root / "data/need-for-madness"
        data.mkdir(parents=True)
        (data / "menu.toml").write_text(
            '[display]\nfullscreen = true\nhdr = true\nmsaa = "4x"\n'
            '[music]\nenabled = true\n[effects]\nenabled = true\n'
        )
        shader_cache = root / "shader-cache" if cold else cache
        shader_cache.mkdir(exist_ok=True)
        env = os.environ.copy()
        env.update(
            NO_COLOR="1",
            RUST_LOG="warn,bevy_render::renderer=info,nfm_perf=trace,"
                     "nfm_game::display::performance=debug",
            XDG_DATA_HOME=str(root / "data"),
            XDG_CONFIG_HOME=str(root / "config"),
            XDG_CACHE_HOME=str(shader_cache),
            MESA_SHADER_CACHE_DIR=str(shader_cache),
        )
        began = datetime.now(timezone.utc).timestamp()
        with log.open("w") as output:
            subprocess.run(
                [binary, "--performance-replay", str(stage)],
                stdout=output, stderr=subprocess.STDOUT,
                env=env, timeout=45, check=True,
            )
        result = measurements(log.read_text(), began)
        settings = (data / "menu.toml").read_text()
        if 'msaa = "4x"' not in settings or "hdr = true" not in settings:
            raise ValueError("Replay failed to restore the persisted HDR/4× settings")
    return result


def regressions(baseline, current):
    if (
        baseline["cold"] != current["cold"]
        or baseline["power"] != current["power"]
        or set(baseline["stages"]) != set(current["stages"])
    ):
        raise ValueError("Baseline must use the same cache policy, power source, and stages")
    if baseline.get("display") != current["display"]:
        raise ValueError("Baseline must use the same resolution, scale, and refresh rate")
    budget = current["budget_ms"]
    for stage, result in current["stages"].items():
        previous = baseline["stages"][stage]
        # The archived laptop report used the short model name.
        if previous["adapter"] != result["adapter"] and not (
            previous["adapter"] == "Radeon 780M" and "Radeon 780M" in result["adapter"]
        ):
            raise ValueError("Baseline must use the same graphics adapter")
        for phase in (
            "menu", "settings", "apply-2x", "apply-4x", "launch", "countdown",
            "driving", "menu-returned", "apply-sdr", "apply-hdr",
        ):
            for key in ("main_ms", "readiness_ms", "gpu_ms"):
                old = previous["phases"].get(phase, {}).get(key)
                new = result["phases"].get(phase, {}).get(key)
                if old is None or new is None:
                    continue
                if new["p99_9_ms"] > max(budget, old["p99_9_ms"] + 0.5):
                    yield f"Stage {stage} {phase} {key} p99.9 rose by {new['p99_9_ms'] - old['p99_9_ms']:.2f} ms"
        for key in ("resume_to_update_ms", "return_to_menu_ms"):
            if result[key] > previous[key] + budget:
                yield f"Stage {stage} {key} rose by {result[key] - previous[key]:.2f} ms"
        old = previous["phases"]["paused"]["main_ms"]
        new = result["phases"]["paused"]["main_ms"]
        if new["samples_per_second"] > old["samples_per_second"] * 1.25 + 1:
            yield f"Stage {stage} paused update rate increased"
        if new["sampled_work_ms_per_second"] > old["sampled_work_ms_per_second"] * 1.25 + 5:
            yield f"Stage {stage} paused main-thread work increased"


def check_power(expected):
    actual = "ac" if AC_ONLINE.read_text().strip() == "1" else "battery"
    if actual != expected:
        raise ValueError(f"Expected {expected} power, found {actual}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/nfm-game"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--stage", type=int, action="append")
    parser.add_argument("--cold", action="store_true")
    parser.add_argument("--power", choices=("ac", "battery"), default="ac")
    options = parser.parse_args()

    check_power(options.power)
    options.output.mkdir(parents=True, exist_ok=False)
    cache = options.output.parent.resolve() / "shader-cache"
    report = {
        "cold": options.cold,
        "power": options.power,
        "stages": {},
    }
    for stage in options.stage or [8, 24, 26]:
        check_power(options.power)
        print(f"Replaying Stage {stage}", flush=True)
        result = replay(
            options.binary.resolve(), stage, options.output, cache, options.cold,
        )
        display = result.pop("display")
        if report.setdefault("display", display) != display:
            raise ValueError("Display changed between stages")
        report["budget_ms"] = 1_000_000 / display["refresh_millihertz"]
        report["stages"][str(stage)] = result
        check_power(options.power)
    (options.output / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    if options.baseline:
        failures = list(regressions(json.loads(options.baseline.read_text()), report))
        if failures:
            raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main()
