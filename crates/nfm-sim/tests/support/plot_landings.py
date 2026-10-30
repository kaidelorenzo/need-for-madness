"""Plot the bounded actual-simulation landing report, streaming its phase CSV.

Requires matplotlib and numpy. This is an optional analysis tool, not a test
oracle or a source of physics constants. See docs/experimental-landing-handoff.md.
"""
import argparse
import csv
from collections import defaultdict
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np


def samples(path):
    result = defaultdict(list)
    with path.open() as stream:
        for row in csv.DictReader(stream):
            if (row["pose"] != "7" or row["forward"] != "282"
                    or row["descent"] not in ("80", "220") or row["stage"] != "final"):
                continue
            rate = round(float(row["hz"]))
            key = (int(row["descent"]), row["mode"], rate)
            result[key].append([
                float(row["seconds"]),
                250 - max(float(row[f"y{k}"]) for k in range(4)),
                float(row["roll"]), float(row["pitch"]),
                -sum(float(row[f"vy{k}"]) for k in range(4)) / 4,
            ])
    return {key: np.array(value) for key, value in result.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("phases", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--baseline", type=Path)
    args = parser.parse_args()
    current = samples(args.phases)
    previous = samples(args.baseline) if args.baseline else {}
    curves = [(current, "source", 21, "Java reference", "#272727", "-")]
    if previous:
        curves += [(previous, "experimental", hz, f"Previous {hz} Hz", color, ":")
                   for hz, color in [(120, "#bd6b15"), (240, "#d35b60")]]
    curves += [(current, "experimental", hz, f"Experimental {hz} Hz", color, style)
               for hz, color, style in [(21, "#9360aa", "--"),
                                         (120, "#2468b4", "-"),
                                         (240, "#21916d", "-")]]
    fig, axes = plt.subplots(4, 2, figsize=(11, 11), constrained_layout=True)
    labels = ["Rigid-wheel clearance (cm)", "Unwrapped roll (degrees)",
              "Unwrapped pitch (degrees)", "Mean upward channel (cm/authored update)"]
    for column, descent in enumerate([80, 220]):
        axes[0, column].set_title(f"40° roll / 25° pitch; descent {descent}")
        for data, mode, hz, label, color, style in curves:
            array = data[(descent, mode, hz)]
            for row in range(4):
                y = array[:, row + 1]
                if row in [1, 2]:
                    y = np.rad2deg(np.unwrap(np.deg2rad(y)))
                axes[row, column].plot(array[:, 0], y, label=label,
                                       color=color, linestyle=style, linewidth=1.4)
        for row in range(4):
            axis = axes[row, column]
            axis.set_ylabel(labels[row])
            axis.set_xlabel("Seconds from initial drop")
            axis.set_xlim(0, 2.5 if row == 0 else .5)
            axis.grid(alpha=.25)
            if row == 0:
                axis.axhline(0, color="black", linewidth=.5)
    handles, names = axes[0, 0].get_legend_handles_labels()
    fig.legend(handles, names, loc="outside lower center", ncol=3)
    fig.suptitle("Landing handoff: trajectory and initial-contact response\n"
                 "Neutral Tornado, forward 282; continuous tick simulation, no fitted bounce gain")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(args.output, metadata={"Date": None})
    if args.output.suffix.lower() == ".svg":
        # Matplotlib emits trailing spaces in multi-line SVG path data.
        args.output.write_text("\n".join(line.rstrip() for line in
                                           args.output.read_text().splitlines()) + "\n")


if __name__ == "__main__":
    main()
