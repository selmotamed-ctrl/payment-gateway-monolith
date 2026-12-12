#!/usr/bin/env python3
"""Run the five R0 A/A pairs or one batch of counterbalanced A/B trials."""

import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
import subprocess


def sha256(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def verify_governor():
    policies = list(Path("/sys/devices/system/cpu/cpufreq").glob("policy*/scaling_governor"))
    if not policies or any(policy.read_text().strip() != "performance" for policy in policies):
        raise ValueError("every CPU policy must use the performance governor")


def run_trial(args, label, snapshot, snapshots):
    verify_governor()
    trial = args.output / label
    trial.mkdir()
    if sha256(snapshot) != snapshots[snapshot]:
        raise ValueError(f"source snapshot changed: {snapshot}")
    # The runner owns the fresh isolated stack and all workload evidence. A
    # nonzero exit stops the batch; this scheduler never silently rerolls a trial.
    subprocess.run([args.runner, str(snapshot), str(trial)], check=True)
    verify_governor()
    metrics = json.loads((trial / "metrics.json").read_text())
    if not isinstance(metrics, dict) or not metrics or any(
        type(value) not in (float, int) or not math.isfinite(value) or value < 0
        for value in metrics.values()
    ):
        raise ValueError(f"missing, non-finite or negative metrics: {trial}")
    return metrics


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--batch-plan", type=Path, required=True)
    parser.add_argument("--predecessor", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--canary", type=Path)
    parser.add_argument("--runner", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--aa", action="store_true")
    parser.add_argument("--pairs", type=int, default=5,
                        help="number of pairs in this batch (bounded by the pre-registered rule)")
    parser.add_argument("--start-pair", type=int, default=1,
                        help="first pair index; keeps the counterbalanced parity of a resumed batch")
    args = parser.parse_args()
    arms = {"A": args.predecessor.resolve(), "B": args.candidate.resolve()}
    if args.canary:
        arms["R0"] = args.canary.resolve()
    snapshots = {path: sha256(path) for path in arms.values()}
    if args.aa and (
        args.pairs != 5 or args.canary or snapshots[arms["A"]] != snapshots[arms["B"]]
    ):
        parser.error("A/A requires five pairs of the same snapshot and no third arm")
    plan_digest = sha256(args.batch_plan)
    verify_governor()
    args.output = args.output.resolve()
    args.runner = args.runner.resolve()
    if args.start_pair < 1:
        parser.error("--start-pair must be >= 1")
    args.output.mkdir()
    (args.output / "perf-gate.md").write_text(
        "# Performance gate evidence\n\n"
        f"- Batch plan SHA-256: `{plan_digest}`\n"
        + "".join(f"- {arm} snapshot: `{snapshots[path]}` (`{path}`)\n" for arm, path in arms.items())
        + "- Verdict: pending review of trial data and gates.\n"
    )
    warm_a = run_trial(args, "warmup-A", arms["A"], snapshots)
    run_trial(args, "warmup-B", arms["B"], snapshots)

    with (args.output / "trials.csv").open("x", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(("pair", "order", "arm", "metric", "value"))
        for pair in range(args.start_pair, args.start_pair + args.pairs):
            order = ("A", "B") if pair % 2 else ("B", "A")
            if "R0" in arms:
                order += ("R0",)
            for arm in order:
                metrics = run_trial(args, f"pair-{pair}-{arm}", arms[arm], snapshots)
                if arm != "R0" and metrics.keys() != warm_a.keys():
                    raise ValueError(f"guarded metric set changed in pair {pair}, arm {arm}")
                writer.writerows(
                    (pair, "/".join(order), arm, metric, value)
                    for metric, value in sorted(metrics.items())
                )
                file.flush()
    if sha256(args.batch_plan) != plan_digest:
        raise ValueError("batch plan changed during measurement")


if __name__ == "__main__":
    main()
