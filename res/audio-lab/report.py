"""Summarize the local synthetic probes without copying any lines of logs."""
import argparse
import csv
from pathlib import Path
import re
from statistics import mean, median

MODES = ("Previous", "Compatible", "Mixed", "Fast")
TRIAL = re.compile(
    r"(Previous|Compatible|Mixed|Fast) markers=(\d+)/(\d+) "
    r"p50_us=(\d+) p95_us=(\d+) max_us=(\d+) median_db=(-?\d+\.\d+) sender_wake_p95_us=(\d+)"
)
MIX = re.compile(
    r"mix level=(-?\d+)dBFS main_gain=(-?\d+\.\d+)dB aux_gain=(-?\d+\.\d+)dB change=(-?\d+\.\d+)dB"
)


def output(folder, filename, columns, rows):
    with (folder / filename).open("w", encoding="ascii", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(columns.split())
        writer.writerows(rows)


def route_summary(folder, path):
    with path.open(encoding="utf-8-sig") as file:
        raw = list(csv.DictReader(file))
    rows = []
    keys = ("profile", "packet_ms", "callback_ms", "policy")
    metrics = ("median_us", "p95_us", "max_us", "discarded_ms", "underrun_ms", "silent_ms")
    groups = {}
    for r in raw:
        key = tuple(r[k] for k in keys)
        groups.setdefault(key, []).append(r)
    if len(groups) != 40 or len(raw) != 480:
        raise ValueError("Expected a complete --sweep run")
    for (profile, packet, callback, policy), data in groups.items():
        if (profile not in ("clean", "wifi", "burst", "spikes", "drift", "early", "recovery", "spread")
                or policy not in ("baseline", "adaptive") or len(data) != 12):
            raise ValueError("Unknown profile or incomplete group")
        values = []
        for key in metrics:
            aggregate = max if key == "max_us" else mean
            result = aggregate(int(r[key]) for r in data)
            values.append(round(result / (1000 if key.endswith("_us") else 1), 2))
        rows.append([profile, int(packet), int(callback), policy, len(data), *values])
    output(folder, "route-summary.csv",
           "profile packet_ms callback_ms policy replays mean_p50_ms mean_p95_ms peak_ms "
           "mean_discarded_ms mean_underrun_ms mean_silent_ms", rows)


def local_summary(folder, paths):
    rows, mix = [], []
    for trial, path in enumerate(paths, 1):
        raw = path.read_bytes()
        text = raw.decode("utf-16" if raw.startswith(b"\xff\xfe") else "utf-8-sig")
        timings, gains = TRIAL.findall(text), MIX.findall(text)
        if ("test result: ok. 1 passed" not in text or tuple(r[0] for r in timings) != MODES
                or [int(r[0]) for r in gains] != [-48, -30, -18, -6] * 2):
            raise ValueError(f"Failed or incomplete probe #{trial}")
        for mode, seen, sent, p50, p95, peak, level, wake in timings:
            if not 0 < int(seen) <= int(sent) == 48 or not 0 < int(p50) <= int(p95) <= int(peak):
                raise ValueError("Invalid marker statistics")
            rows.append([trial, mode, int(seen), int(sent), int(p50) / 1000, int(p95) / 1000,
                         int(peak) / 1000, float(level), int(wake) / 1000])
        for index, (level, primary, aux, change) in enumerate(gains):
            mix.append([trial, 1 + index // 4, int(level), float(primary), float(aux), float(change)])
    output(folder, "latency.csv",
           "trial mode detected sent p50_ms p95_ms max_ms median_gain_db sender_wake_p95_ms", rows)
    output(folder, "mix-levels.csv",
           "trial pass level_dbfs main_gain_db auxiliary_gain_db change_db", mix)
    for mode in MODES:
        group = [r for r in rows if r[1] == mode]
        print(mode, "detected", sum(r[2] for r in group), "of", sum(r[3] for r in group),
              "median of trial P50/P95 (ms)", median(r[4] for r in group), median(r[5] for r in group),
              "highest (ms)", max(r[6] for r in group))
    for label, i in (("main gain", 3), ("secondary gain", 4), ("short-term change", 5)):
        print(label, "dB", min(r[i] for r in mix), max(r[i] for r in mix))


def sustained_summary(folder, paths):
    rows = []
    extremes = []
    unusual = re.compile(
        r"extreme end_s=(\d+) min_main_db=(-?\d+\.\d+) min_aux_db=(-?\d+\.\d+) "
        r"min_power_db=(-?\d+\.\d+) max_abs_hz=(\d+\.\d+)(?=\s|$)"
    )
    pattern = re.compile(
        r"steady end_s=(\d+) windows=(\d+) main_db=(-?\d+\.\d+) aux_db=(-?\d+\.\d+) "
        r"main_p05_db=(-?\d+\.\d+) aux_p05_db=(-?\d+\.\d+) dips=(\d+) "
        r"power_db=(-?\d+\.\d+) power_p05_db=(-?\d+\.\d+) freq_p95_hz=(-?\d+\.\d+) "
        r"losses=(\d+) shifted=(\d+)"
    )
    for trial, path in enumerate(paths, 1):
        raw = path.read_bytes()
        text = raw.decode("utf-16" if raw.startswith(b"\xff\xfe") else "utf-8-sig")
        mode = re.search(r"route=(Previous|Compatible|Mixed|Fast)\b", text)
        bins = pattern.findall(text)
        span = re.search(r"steady_duration_s=(\d+)", text)
        duration = int(span[1]) if span else 120
        if ("test result: ok. 1 passed" not in text or mode is None
                or duration not in (120, 1800)
                or [int(r[0]) for r in bins] != list(range(10, duration + 1, 10))):
            raise ValueError(f"Failed or incomplete sustained probe #{trial}")
        # Keep four independent extrema in their original ten-second bin.
        # A loudness dip and a frequency shift need not be simultaneous.
        marked = [r[0] for r in bins if any(int(r[k]) for k in (6, 10, 11))]
        details = unusual.findall(text)
        if duration == 1800 or details:
            if [r[0] for r in details] != marked:
                raise ValueError(f"Missing or mismatched sustained extremes #{trial}")
            extremes.extend([mode[1], trial, *detail] for detail in details)
        for r in bins:
            if int(r[1]) < 475 or any(int(r[k]) > int(r[1]) for k in (6, 10, 11)):
                raise ValueError("Invalid sustained observations")
            rows.append([mode[1], trial, *r])
        print(mode[1], "windows / tone dips / power losses / pitch deviations",
              [sum(int(r[k]) for r in bins) for k in (1, 6, 10, 11)])
    output(folder, "steady.csv",
           "mode trial end_s windows main_db aux_db main_p05_db aux_p05_db tone_dips "
           "power_db power_p05_db freq_p95_hz power_losses pitch_deviations", rows)
    output(folder, "steady-extremes.csv",
           "mode trial end_s min_main_db min_aux_db min_power_db max_abs_hz", extremes)


def interruption_summary(folder, paths):
    rows = []
    pattern = re.compile(r"stall packet_ms=(\d+) active=(\d+) weak=(\d+) "
                         r"last_signal_ms=(\d+) quiet_blocks=(\d+)")
    for trial, path in enumerate(paths, 1):
        raw = path.read_bytes()
        text = raw.decode("utf-16" if raw.startswith(b"\xff\xfe") else "utf-8-sig")
        records = [tuple(map(int, row)) for row in pattern.findall(text)]
        if "test result: ok. 1 passed" not in text or [r[0] for r in records] != [5, 10]:
            raise ValueError(f"Failed or incomplete interruption probe #{trial}")
        for record in records:
            _, active, weak, tail, quiet = record
            if active < 330 or weak >= 20 or tail >= 250 or quiet < 15:
                raise ValueError("Invalid recovery or revocation observations")
            rows.append([trial, *record])
    output(folder, "interruptions.csv",
           "trial packet_ms both_tones_20ms weak_power_20ms last_signal_ms quiet_10ms", rows)
    print("Interruption and permission checks", len(rows), "last signal range (ms)",
          min(row[-2] for row in rows), max(row[-2] for row in rows))


def network_summary(folder, paths):
    pattern = re.compile(
        r"gate round=([1-6]) profile=(Fixed|Jitter|Blocked) mode=(Previous|Compatible|Mixed|Fast) "
        r"marker=(\d+) ingress_us=(\d+) delay_us=(\d+) gain_db=(NA|-?\d+\.\d{2})"
    )
    profiles = ("Fixed", "Jitter", "Blocked")
    expected = {(p, m, n) for p in profiles for m in MODES for n in range(24)}
    rounds = set()
    rows = []
    for trial, path in enumerate(paths, 1):
        raw = path.read_bytes()
        text = raw.decode("utf-16" if raw.startswith(b"\xff\xfe") else "utf-8-sig")
        records = pattern.findall(text)
        keys = {(r[1], r[2], int(r[3])) for r in records}
        if ("test result: ok. 1 passed" not in text or keys != expected or len(records) != len(keys)
                or len({r[0] for r in records}) != 1 or records[0][0] in rounds):
            raise ValueError(f"Incomplete or duplicate gated delivery probe #{trial}")
        rounds.add(records[0][0])
        for run, profile, mode, index, ingress, delay, gain in records:
            at, elapsed, marker = int(ingress), int(delay), int(index)
            if at <= 0 or (elapsed == 0) != (gain == "NA"):
                raise ValueError("Invalid timing or missing marker status")
            blocked = int(profile == "Blocked" and marker % 4 == 1)
            rows.append([int(run), profile, mode, marker, blocked, at, int(elapsed > 0),
                         elapsed if elapsed else "NA", gain])
    rows.sort()
    output(folder, "network.csv", "round profile mode marker targeted_stall ingress_us "
           "detected delay_us gain_db", rows)
    # Nearest-rank across all *detected* markers. Report misses separately
    # to avoid ranking policies by their survivors alone.
    summary = []
    for profile in profiles:
        for mode in MODES:
            group = [r for r in rows if r[1:3] == [profile, mode]]
            for name, items in [("all", group),
                                ("targeted", [r for r in group if r[4]]),
                                ("others", [r for r in group if not r[4]])]:
                if not items or (profile != "Blocked" and name != "all"):
                    continue
                found = [r for r in items if r[6]]
                latencies = sorted(r[7] for r in found)
                quantiles = [round(latencies[(len(found)*p-1)//100] / 1000, 3)
                             if found else "NA" for p in (50, 95, 100)]
                level = round(median(float(r[8]) for r in found), 2) if found else "NA"
                summary.append([profile, mode, name, len(items), len(found), *quantiles, level])
                if name == "all":
                    print(profile, mode, "received / sent", len(found), len(group),
                          "P50 / P95 / max ms", *quantiles)
    output(folder, "network-summary.csv", "profile mode markers sent detected p50_ms p95_ms "
           "max_ms median_gain_db", summary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--sweep", type=Path)
    parser.add_argument("--probes", type=Path, nargs="+")
    parser.add_argument("--steady", type=Path, nargs="+")
    parser.add_argument("--interruptions", type=Path, nargs="+")
    parser.add_argument("--network", type=Path, nargs="+")
    args = parser.parse_args()
    if not (args.sweep or args.probes or args.steady or args.interruptions or args.network):
        parser.error("Give a sweep CSV or one or more synthetic probe logs")
    args.out.mkdir(parents=True, exist_ok=True)
    if args.network:
        network_summary(args.out, args.network)
    if args.interruptions:
        interruption_summary(args.out, args.interruptions)
    if args.sweep:
        route_summary(args.out, args.sweep)
    if args.steady:
        sustained_summary(args.out, args.steady)
    if args.probes:
        local_summary(args.out, args.probes)
