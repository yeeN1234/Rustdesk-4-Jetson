"""Check the two reviewed desktop previews for embedded build paths. No installation or path output."""
import argparse
from collections import Counter
from io import BytesIO
import json
from pathlib import Path
import re
import tarfile
from zipfile import BadZipFile, ZipFile

from verify_preview import LEGACY_PREVIEW_FILES, PREVIEW_FILES, ROOT, require, sha


def patterns(workspace):
    # Match ASCII-compatible byte paths and little-endian UTF-16. Workspaces may
    # use different path separators, including escaped backslashes.
    variants = []
    for original in {str(workspace), str(workspace).lower(), str(workspace).upper()}:
        normalized = original.replace("\\", "/").rstrip("/")
        require(len(normalized) >= 3, "Specify a workspace directory, not a drive root")
        variants.extend(normalized.replace("/", slash) for slash in ("/", "\\", "\\\\"))
    return {s.encode(encoding).lower() for s in variants for encoding in ("utf8", "utf-16le")}


def profile_hit(data, unix):
    # A standalone "/home/" or URL component is common in desktop binaries.
    # Count only a complete profile component and following separator.
    token = b"/home/" if unix else b"users"
    # Unix program constants can be adjacent. Restrict this heuristic to
    # common account names rather than swallowing a whole command as a path.
    shape = token.decode() + r"[\w.-]{1,128}\$?/" if unix else r"[a-z]:[\\/]+users[\\/]+[^\\/\x00-\x1f:]{1,128}[\\/]"
    for wide in (False, True):
        needle = token.decode().encode("utf-16le") if wide else token
        start = data.find(needle)
        while start != -1:
            step = 2 if wide else 1
            offset = start - min(start // step, 8) * step
            part = data[offset:start + 160*step].decode("utf-16le" if wide else "utf8", "replace")
            if re.search(shape, part):
                return True
            start = data.find(needle, start + len(needle))
    return False


def count_paths(blobs, expressions):
    counts = Counter()
    files = 0
    for blob in blobs:
        files += 1
        lowered = blob.lower()
        if any(part in lowered for part in expressions):
            counts["workspace"] += 1
        if profile_hit(lowered, False):
            counts["windows_profile"] += 1
        if profile_hit(lowered, True):
            counts["unix_home"] += 1
    return {"scanned": files, "possible_paths": dict(counts)}


def reviewed(path, platform):
    allowed = {name: digest for _, name, digest in (PREVIEW_FILES[platform], LEGACY_PREVIEW_FILES[platform])}
    require(path.name in allowed and path.is_file() and not path.is_symlink(), "Unexpected local preview")
    data = path.read_bytes()
    require(sha(data) == allowed[path.name], "Preview differs from reviewed build")
    return data


def audit(windows, payload, ubuntu, workspace=ROOT):
    require((windows is None) == (payload is None), "The Windows update requires its original ZIP")
    require(windows is not None or ubuntu is not None, "Select a reviewed local preview")
    checks = patterns(workspace)
    results = {}
    if windows is not None:
        exe = reviewed(windows, "windows-x64")
        data = payload.read_bytes()
        require(len(data) > 0 and exe.count(data) == 1, "This ZIP is not embedded in the reviewed EXE")
        splits = exe.split(data, 1)
        results["updater"] = count_paths([b"\x00".join(splits)], checks)
        with ZipFile(BytesIO(data)) as z:
            require(len(z.infolist()) == 91 and sum(i.file_size for i in z.infolist()) < 256 * 1024 ** 2,
                    "Unexpected Windows files")
            results["windows-x64"] = count_paths((z.read(i) for i in z.infolist()), checks)
    if ubuntu is not None:
        package = reviewed(ubuntu, "ubuntu-x64")
        with tarfile.open(fileobj=BytesIO(package), mode="r|xz") as t:
            results["ubuntu-x64"] = count_paths((t.extractfile(i).read() for i in t if i.isfile()), checks)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("windows", "payload", "ubuntu"):
        parser.add_argument("--" + name, type=Path)
    parser.add_argument("--workspace", default=str(ROOT), help="Build directory prefix used at compile time")
    args = parser.parse_args()
    try:
        result = audit(args.windows, args.payload, args.ubuntu, args.workspace)
    except (OSError, BadZipFile, ValueError, tarfile.TarError):
        parser.error("Cannot check these inputs. Use the exact reviewed artifacts and a directory prefix.")
    print(json.dumps(result, indent=2, sort_keys=True))
    return int(any(item["possible_paths"] for item in result.values()))


if __name__ == "__main__":
    raise SystemExit(main())
