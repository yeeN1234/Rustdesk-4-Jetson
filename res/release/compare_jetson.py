"""Compare the per-source-second markers exported by the Jetson phase test."""
import argparse
import csv
import re
import statistics
from itertools import groupby
from pathlib import Path

FIELDS = ("scenario", "version", "trial", "second", "drawn", "observed")
STARTS = {"固定偏移": "fixed", "自然起始": "natural"}
PHASES = ("前測", "後測")


def normalized(rows, before, after, seconds=12):
    if before == after or not all(re.fullmatch(r"[0-9]+(?:\.[0-9]+){2,4}", x) for x in (before, after)):
        raise ValueError("Use distinct numeric versions")
    if not 1 <= seconds <= 3600:
        raise ValueError("Unexpected trial duration")
    versions = dict(zip(PHASES, (before, after)))
    data, trials = {}, {}
    for row in rows:
        mode, phase = STARTS[row["模式"]], row["階段"]
        version = versions[phase]
        trial, second, drawn, seen, missed = (int(row[k]) for k in ("輪次", "來源秒", "繪製", "實見", "未見"))
        if not (1 <= trial <= 10000 and 1 <= second <= seconds and 0 <= seen <= drawn <= 1000):
            raise ValueError("Unexpected sample range")
        if drawn - seen != missed or any(int(row[f"實見≤{n}"]) != (seen <= n) for n in (32, 38)):
            raise ValueError("Inconsistent sample")
        key = (mode, version, trial, second)
        if key in data:
            raise ValueError("Duplicate second")
        data[key] = (drawn, seen)
        trials.setdefault((mode, version), set()).add(trial)
    if not data:
        raise ValueError("No marker data")
    for mode in {row[0] for row in data}:
        a = trials.get((mode, before), set())
        b = trials.get((mode, after), set())
        if a != b or a != set(range(1, len(a) + 1)):
            raise ValueError("Unequal trials or missing trial")
    if sum(map(len, trials.values())) * seconds != len(data):
        raise ValueError("Incomplete trial")
    return [(*k, *data[k]) for k in sorted(data)]


def summarize(data, threshold):
    if not 0 <= threshold <= 1000:
        raise ValueError("Unexpected threshold")
    for (mode, version), trial in groupby(data, key=lambda r: r[:2]):
        values, longest, run = [], 0, 0
        for _, _, _, second, _, value in trial:
            # Two consecutive trials are not one continuous recording.
            if second == 1:
                run = 0
            run = run + 1 if value <= threshold else 0
            longest = max(run, longest)
            values.append(value)
        yield (mode, version, len(values), statistics.mean(values), min(values),
               sum(x <= threshold for x in values), longest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path, help="phase-seconds.csv for both versions")
    parser.add_argument("--before", required=True)
    parser.add_argument("--after", required=True)
    parser.add_argument("--seconds", type=int, default=12, help="source seconds per trial")
    parser.add_argument("--threshold", type=int, default=32, help="count seconds at or below this rate")
    parser.add_argument("--out", type=Path, help="new numeric export, excludes all other input columns")
    args = parser.parse_args()
    try:
        with args.csv.open(encoding="utf-8-sig", newline="") as source:
            reader = csv.DictReader(source)
            if reader.fieldnames and len(set(reader.fieldnames)) != len(reader.fieldnames):
                raise ValueError("Repeated header")
            rows = normalized(reader, args.before, args.after, args.seconds)
        result = list(summarize(rows, args.threshold))
        if args.out:
            with args.out.open("x", encoding="ascii", newline="") as out:
                csv.writer(out, lineterminator="\n").writerows([FIELDS, *rows])
    except (OSError, ValueError, KeyError, TypeError, csv.Error):
        parser.error("Cannot verify the input or write a new output. Check versions, trial lengths and paths.")
    print(f"scenario version seconds mean minimum at_or_below_{args.threshold} longest_s")
    for mode, version, n, mean, minimum, count, longest in result:
        print(mode, version, n, f"{mean:.2f}", minimum, count, longest)


if __name__ == "__main__":
    main()
