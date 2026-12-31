"""Build a deterministic RustDesk Nexus Ubuntu x64 preview from a reviewed Flutter bundle."""
import argparse
from pathlib import Path
import tarfile
from tempfile import TemporaryDirectory

from verify_preview import ROOT, require, sha, ubuntu, ubuntu_member, ubuntu_release


def pack(bundle, copyright_file, destination):
    _, root = ubuntu_release()
    require(bundle.is_dir() and not bundle.is_symlink(), "Expected a local Flutter bundle")
    require(b"libvpx" in copyright_file.read_bytes().lower(), "Missing libvpx copyright")
    extra = {"LICENCE": ROOT / "LICENCE", "NOTICE-libvpx.txt": copyright_file,
             "README.zh-TW.md": ROOT / "res/release/UBUNTU.zh-TW.md"}
    files = {}
    for source in bundle.rglob("*"):
        require(not source.is_symlink(), "Unexpected link")
        if source.is_dir():
            continue
        rel = source.relative_to(bundle).as_posix()
        ubuntu_member(rel)
        require(source.is_file() and rel not in extra, "Unexpected file or collision")
        files[rel] = source
    files.update(extra)
    destination.mkdir(exist_ok=True, parents=True)
    with TemporaryDirectory(dir=destination) as work:
        output = Path(work) / (root + ".tar.xz")
        with tarfile.open(output, "w:xz", preset=5) as archive:
            for name, path in sorted(files.items()):
                entry = tarfile.TarInfo(root + "/" + name)
                entry.mode = 0o755 if name == "rustdesk" else 0o644
                entry.size = path.stat().st_size
                with path.open("rb") as data:
                    archive.addfile(entry, data)
        details = ubuntu(output)
        final = destination / output.name
        digest = sha(output.read_bytes())
        if final.exists():
            require(sha(final.read_bytes()) == digest, "Different preview exists. Use another output directory.")
        else:
            output.rename(final)
        print(digest, final.name, details["files"], "files")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--libvpx-copyright", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    pack(args.bundle, args.libvpx_copyright, args.out)
