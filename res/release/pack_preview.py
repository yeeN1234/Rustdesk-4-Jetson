"""Repack the reviewed RustDesk Nexus preview offline. Never install, run or upload a build."""
import argparse
import csv
import json
import posixpath
import re
from hashlib import sha256
from html.parser import HTMLParser
from io import BytesIO
from pathlib import Path, PurePosixPath
from urllib.parse import urlsplit
from zipfile import ZIP_DEFLATED, ZIP_STORED, BadZipFile, ZipFile, ZipInfo

from verify_preview import PREVIEW_FILES, preview_notes, require

GUIDES = ("audio", "driver", "mic", "platforms", "release", "tests", "ubuntu", "windows")
NOTES = "rustdesk-nexus-preview-r12.zh-TW.md"
EVIDENCE = "rustdesk-nexus-validation.zip"
SUMS = "SHA256SUMS.txt"
BINARY = {item[1]: item[2] for item in PREVIEW_FILES.values()}
METER = "paired-clock.html"
FILES = ("index.html", METER, NOTES, EVIDENCE, *BINARY,
         *(name + ".sha256" for name in BINARY), *(f"guide/{name}.html" for name in GUIDES))
ROOT = Path(__file__).resolve().parents[2]
MEASUREMENTS = {
    "codec-matrix", "speech", "dictation", "dictation-short", "dictation-match", "dictation-short-matched",
    "steady", "steady-30min", "steady-30min-r12", "route-summary",
    "steady-extremes-30min", "steady-extremes-30min-r12",
    "wire-22.04", "wire-24.04", "wire-arm64", "pw-cross", "jetson-history",
    *(f"{base}{rev}" for base in ("latency", "mix-levels", "interruptions") for rev in ("", "-r12")),
    *(f"{base}{rev}" for base in ("network", "network-summary") for rev in ("", "-r11", "-r12")),
}


def digest(data):
    return sha256(data).hexdigest()


def text_file(data, name):
    text = data.decode("utf-8-sig")
    require("\0" not in text and not re.search(
        r"(?i)(?:[a-z]:[\\/]users[\\/]|(?<!/tmp)/home/[^ /]+/|-----BEGIN \w+ PRIVATE KEY)", text),
        f"Possible local path, key or binary in {name}")
    return text


def check_link(page, target):
    parts = urlsplit(target)
    if parts.scheme:
        require(parts.scheme == "https" and parts.hostname and not parts.username
                and not parts.password, f"Unexpected external link in {page}")
        return
    require(not parts.netloc and not target.startswith("/") and "\\" not in parts.path,
            f"Unexpected absolute link in {page}")
    if parts.path:
        rel = posixpath.normpath(posixpath.join(posixpath.dirname(page), parts.path))
        require(rel in (*FILES, SUMS), f"Link outside the reviewed preview in {page}")


class Links(HTMLParser):
    def __init__(self, page):
        super().__init__()
        self.page = page
        self.downloads = set()

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "a" and "href" in attrs:
            check_link(self.page, attrs["href"])
            if "download" in attrs:
                self.downloads.add(attrs["href"])


def check_steady(summary, details):
    """This preview has four distinct 30-minute runs and an extrema row per flagged bin."""
    header = ("mode trial end_s windows main_db aux_db main_p05_db aux_p05_db tone_dips "
              "power_db power_p05_db freq_p95_hz power_losses pitch_deviations")
    extreme = "mode trial end_s min_main_db min_aux_db min_power_db max_abs_hz"
    routes = {"Fast", "Mixed", "Previous", "Compatible"}

    def records(text, fields):
        reader = csv.reader(text.splitlines())
        require(next(reader, None) == fields.split(), "Incorrect steady columns")
        for row in reader:
            require(len(row) == len(fields.split()) and row[0] in routes
                    and row[1] in ("1", "2", "3", "4") and row[2].isdigit()
                    and all(re.fullmatch(r"-?[0-9]{1,5}(?:\.[0-9]{1,6})?", v) for v in row[3:]),
                    "Invalid steady observation")
            yield (row[0], int(row[1]), int(row[2])), row

    trials = {}
    totals = dict.fromkeys(routes, 0)
    blocks = {(m, t) for m in routes for t in range(10, 1801, 10)}
    flagged = set()
    for key, row in records(summary, header):
        mode, trial, end = key
        require((mode, end) in blocks and trials.setdefault(mode, trial) == trial,
                "Repeated or misplaced steady observation")
        blocks.remove((mode, end))
        count = int(row[3])
        totals[mode] += count
        flags = [int(row[i]) for i in (8, 12, 13)]
        require(count >= 475 and all(0 <= n <= count for n in flags) and sum(flags[1:]) <= count,
                "Impossible steady counts")
        if any(flags):
            flagged.add(key)
    require(not blocks and len(set(trials.values())) == 4 and set(totals.values()) == {90000},
            "Incomplete steady runs")
    for key, row in records(details, extreme):
        require(key in flagged and float(row[6]) >= 0, "Unexpected steady extreme")
        flagged.remove(key)
    require(not flagged, "Missing steady extremes")


def inspect_evidence(data):
    with ZipFile(BytesIO(data)) as z:
        names = z.namelist()
        require(len(names) == len({n.casefold() for n in names}), "Duplicate evidence")
        require(sum(f.file_size for f in z.infolist()) < 24 * 1024 * 1024, "Unexpected evidence size")
        for item in z.infolist():
            name = item.filename
            rel = PurePosixPath(name)
            require(re.fullmatch(r"[a-zA-Z0-9._/-]+", name) and not rel.is_absolute()
                    and ".." not in rel.parts and str(rel) == name and not item.is_dir()
                    and (item.external_attr >> 16) & 0o170000 in (0, 0o100000),
                    "Invalid evidence member")
            blob = z.read(item)
            text = text_file(blob, name)
            if name == "README.txt":
                continue
            if name.startswith("data/"):
                if name == "data/builds.json":
                    continue
                require(len(rel.parts) == 2 and rel.suffix == ".csv" and rel.stem in MEASUREMENTS
                        and re.fullmatch(r"[-a-zA-Z0-9+_., \r\n]+", text), "Unexpected measurement")
                continue
            require(name.startswith(("docs/", "res/release/", "res/audio-lab/"))
                    or name in {"LICENCE", "res/windows-audio-driver/README.zh-TW.md",
                                "res/windows-mic-update/README.zh-TW.md", "examples/mic_loopback.rs",
                                "libs/base/src/mic_audio.rs", "src/microphone/audio/probe.rs",
                                "src/microphone/audio/probe/network.rs"}, "Unexpected evidence path")
            allowed = rel.suffix in {"", ".py", ".rs", ".md", ".txt", ".sh", ".cpp", ".ps1"}
            require(allowed or rel.name.startswith("Dockerfile.") or name in {
                "res/audio-lab/test_paired_clock.cjs", "res/audio-lab/Dictation.cs",
                "res/release/field-trials.html",
            },
                    "Unexpected file type")
            path = ROOT / name
            require(path.is_file() and not path.is_symlink() and path.resolve().is_relative_to(ROOT)
                    and path.read_bytes().replace(b"\r\n", b"\n") == blob.replace(b"\r\n", b"\n"),
                    f"Evidence differs from local source: {name}")
        required = {"data/builds.json", "data/latency-r12.csv", "data/mix-levels-r12.csv",
                    "data/interruptions-r12.csv", "data/network-r12.csv", "data/network-summary-r12.csv",
                    "data/steady-30min.csv", "data/steady-30min-r12.csv",
                    "data/steady-extremes-30min.csv", "data/steady-extremes-30min-r12.csv",
                    "data/speech.csv", "data/dictation.csv", "data/dictation-short.csv", "data/dictation-match.csv",
                    "data/dictation-short-matched.csv",
                    "data/wire-arm64.csv", "data/pw-cross.csv",
                    "data/jetson-history.csv"}
        require(required.issubset(names), "Missing measurements")
        for tag in ("", "-r12"):
            check_steady(z.read(f"data/steady-30min{tag}.csv").decode("ascii"),
                         z.read(f"data/steady-extremes-30min{tag}.csv").decode("ascii"))
        report = json.loads(z.read("data/builds.json"))
        require(isinstance(report, dict) and set(report) == {"scope", "builds"}
                and report["scope"] == "local-structural-inspection-only" and isinstance(report["builds"], list),
                "Unexpected report format")
        keys = {"platform", "kind", "file", "bytes", "sha256"}
        for item in report["builds"]:
            require(isinstance(item, dict) and keys <= set(item)
                    and set(item) <= keys | {"version", "max_glibc", "payload_sha256", "core_sha256", "files"}
                    and all(re.fullmatch(r"[a-zA-Z0-9._+-]+", str(v)) for v in item.values()),
                    "Unexpected build entry")
        return report


def reviewed(folder):
    require((folder / SUMS).is_file() and not (folder / SUMS).is_symlink(), "Missing checksum file")
    checks = {}
    for line in (folder / SUMS).read_text(encoding="utf-8").splitlines():
        require(re.fullmatch(r"[a-f0-9]{64}  [a-zA-Z0-9_./-]+", line)
                and line[66:] not in checks, "Malformed or repeated checksum")
        checks[line[66:]] = line[:64]
    files = {}
    # Deliberately select exact paths. Never recurse into developer/ or old builds.
    for name in FILES:
        path = folder / name
        require(not path.is_symlink() and not path.parent.is_symlink() and path.resolve().is_relative_to(folder)
                and path.is_file(), f"Missing or unsafe path: {name}")
        data = path.read_bytes()
        require(checks.get(name) == digest(data), f"Checksum failed for {name}")
        if name in BINARY:
            require(BINARY[name] == digest(data), "Unknown build")
        elif name == EVIDENCE:
            report = inspect_evidence(data)
        else:
            text = text_file(data, name)
            if name == METER:
                original = ROOT / "res" / "audio-lab" / METER
                require(text == original.read_text(encoding="utf-8"), "Measurement tool differs from source")
            if name.endswith(".html"):
                parser = Links(name)
                parser.feed(text)
                parser.close()
                if name == "index.html":
                    require(set(BINARY) | {EVIDENCE} <= parser.downloads, "Missing downloads")
        files[name] = data
    for name, checksum in BINARY.items():
        expected = f"{checksum}  {name}\n".encode()
        require(files[name + ".sha256"] == expected, f"Standalone checksum failed for {name}")
    require(files[NOTES] == preview_notes(report).encode(), "Draft differs from reviewed release")
    files[SUMS] = "".join(f"{digest(files[n])}  {n}\n" for n in sorted(files)).encode()
    return files


def archive(files):
    result = BytesIO()
    with ZipFile(result, "w") as z:
        for name, body in sorted(files.items()):
            info = ZipInfo(name, (2026, 12, 30, 0, 0, 0))
            info.external_attr = 0o100644 << 16
            method = ZIP_STORED if name.endswith((".exe", ".xz", ".zip")) else ZIP_DEFLATED
            z.writestr(info, body, compress_type=method)
    result = result.getvalue()
    with ZipFile(BytesIO(result)) as z:
        require(set(z.namelist()) == set(files) and all(z.read(n) == b for n, b in files.items()),
                "Archive round trip failed")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="Reviewed local preview including SHA256SUMS.txt")
    parser.add_argument("--out", type=Path, help="Optional new .zip, omitted for verification only")
    args = parser.parse_args()
    try:
        folder = args.folder.resolve(strict=True)
        files = reviewed(folder)
        data = archive(files)
        if args.out:
            require(re.fullmatch(r"[a-zA-Z0-9_.-]+\.zip", args.out.name)
                    and not args.out.resolve().is_relative_to(folder), "Choose a new ZIP outside the input")
            checksum = args.out.with_suffix(".zip.sha256")
            require(not args.out.exists() and not checksum.exists(), "Refusing to overwrite a preview")
            with args.out.open("xb") as stream:
                stream.write(data)
            with checksum.open("xb") as stream:
                stream.write(f"{digest(data)}  {args.out.name}\n".encode())
        print(f"{len(files)} files, {len(data)} bytes, SHA-256 {digest(data)}")
    except (BadZipFile, KeyError, OSError, TypeError, ValueError) as err:
        parser.error(str(err))


if __name__ == "__main__":
    main()
