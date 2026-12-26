"""Cross-language contracts not checked by the individual compilers. Run at repo root."""
import os
import re
import subprocess
import sys
import unittest
from collections import Counter
from pathlib import Path


def git(*args):
    return subprocess.check_output(["git", *args]).decode("utf-8")


def files(*patterns):
    paths = git("ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *patterns)
    return [Path(p) for p in paths.split("\0") if p and Path(p).is_file()]


def read(path):
    return Path(path).read_text(encoding="utf-8")


class Android(unittest.TestCase):
    def test_ffi(self):
        kotlin = Path("flutter/android/app/src/main/kotlin")
        ffi = kotlin / "ffi.kt"
        source = read(ffi)
        self.assertRegex(source, r"(?m)^package\s+ffi\s*$")
        self.assertRegex(source, r"(?m)^object\s+FFI\s*\{")
        natives = re.compile(r"\bexternal\s+fun\s+(\w+)\s*\(")
        declarations = re.findall(r"\bexternal\s+fun\s+(\w+)\s*\(([^)]*)\)(?:\s*:\s*(\w+))?", source)
        expected = {}
        for name, args, result in declarations:
            symbol = "Java_ffi_FFI_" + name.replace("_", "_1")
            self.assertNotIn(symbol, expected, "overloaded JNI exports need signatures")
            expected[symbol] = (re.findall(r":\s*(\w+)", args), result or "Unit")
        self.assertTrue(expected)
        self.assertEqual(len(natives.findall(source)), len(expected))
        kept = set()
        for path in files("flutter/android/*.kt"):
            text = read(path)
            if path != ffi:
                self.assertNotRegex(text, natives, str(path))
            kept.update(re.findall(
                r"@(?:androidx\.annotation\.)?Keep\s+(?:@\w+(?:\([^\n]*\))?\s+)*fun\s+(\w+)\s*\(", text
            ))

        exports = []
        signature = re.compile(
            r'#\[(?:no_mangle|unsafe\(no_mangle\))\]\s+pub\s+(?:unsafe\s+)?extern\s+"system"\s+'
            r'fn\s+(Java_\w+)\s*\(([^)]*)\)\s*(?:->\s*([\w:]+))?\s*\{'
        )
        primitive = {
            "Unit": "", "Boolean": "jboolean", "Byte": "jbyte", "Short": "jshort",
            "Char": "jchar", "Int": "jint", "Long": "jlong", "Float": "jfloat", "Double": "jdouble",
        }
        for path in files("src/*.rs", "libs/*.rs"):
            text = read(path)
            self.assertNotIn("com/carriez", text, str(path))
            if "Java_" not in text:
                continue
            bindings = signature.findall(text)
            self.assertCountEqual(
                re.findall(r"\bfn\s+(Java_\w+)\s*\(", text), [b[0] for b in bindings], str(path)
            )
            for symbol, args, result in bindings:
                exports.append(symbol)
                self.assertIn(symbol, expected)
                params, ret = expected[symbol]
                types = [a.rsplit(":", 1)[-1].strip() for a in args.split(",") if a.strip()]
                self.assertEqual(len(types), len(params) + 2, symbol)
                self.assertEqual(types[0], "JNIEnv", symbol)
                self.assertIn(types[1], {"JClass", "JObject"}, symbol)
                for param, actual in zip(params, types[2:]):
                    accepted = {primitive[param]} if param in primitive else {"JObject", "J" + param}
                    self.assertIn(actual, accepted, symbol)
                self.assertEqual(result.split("::")[-1], primitive.get(ret, "j" + ret.lower()), symbol)
        self.assertCountEqual(exports, expected)
        calls = re.findall(
            r'(?:\.call_method\(\s*[^,]+,|_call_clipboard_manager\()\s*"(\w+)"',
            read("libs/scrap/src/android/ffi.rs"),
        )
        self.assertTrue(calls)
        self.assertFalse(set(calls) - kept, f"missing @Keep: {sorted(set(calls) - kept)}")


class Interfaces(unittest.TestCase):
    def test_jetson_switches(self):
        switch = r"RUSTDESK_(?:JETSON|X11|MOUSE)_[A-Z0-9_]+"
        runtime = set()
        for path in files("src/*.rs", "libs/*.rs"):
            runtime.update(re.findall(rf'"({switch})"', read(path)))
        runtime.discard("RUSTDESK_JETSON_FAULT")  # Only compiled for fault-injection tests.
        self.assertTrue(runtime)
        for path in ("README.md", "README.zh-TW.md", "jetson/scripts/build-deb.sh"):
            self.assertEqual(set(re.findall(rf"({switch})=0\b", read(path))), runtime, path)

    def test_web_bridge(self):
        dart = read("flutter/lib/web/bridge.dart").split("class RustdeskImpl {", 1)[1]
        methods = {
            name: result
            for result, name in re.findall(r"^  (\w[\w<>, ?.\[\]]*) (\w+)\s*\(", dart, re.M)
        }
        functions = re.findall(
            r"^pub (?:async )?fn (\w+)\(([^{}]*?)\{", read("src/flutter_ffi.rs"), re.M
        )
        self.assertTrue(functions)
        for name, signature in functions:
            # The web runtime registers JS callbacks and reads common values synchronously.
            if name in {"start_global_event_stream", "session_get_common"}:
                continue
            with self.subTest(function=name):
                dart_name = re.sub(r"(?:_|(?<=\d))([a-z0-9])", lambda m: m[1].upper(), name)
                result = methods.get(dart_name)
                self.assertIsNotNone(result, "missing RustdeskImpl method")
                expected = "Stream" if "StreamSink<" in signature else (
                    "sync" if "SyncReturn<" in signature else "Future"
                )
                kind = result.split("<", 1)[0]
                self.assertEqual(kind if kind in {"Stream", "Future"} else "sync", expected)

    def test_shared_dart_does_not_import_js(self):
        for path in files("flutter/lib/*.dart"):
            if Path("flutter/lib/web") in path.parents:
                continue
            if path.name.startswith("web_") or path.name.endswith("_web.dart"):
                continue
            self.assertNotRegex(read(path), r"""(?m)^\s*(?:import|export)\s+['"]dart:js""", str(path))

    def test_dart_discovery(self):
        workflow = read(".github/workflows/flutter-build.yml")
        for path in files("flutter/*_test.dart"):
            self.assertIn(Path("flutter/test"), path.parents, str(path))
            if re.search(r"""@TestOn\(\s*['"]browser['"]""", read(path)):
                target = path.relative_to("flutter").as_posix()
                self.assertRegex(
                    workflow, rf"(?m)^\s*(?:run: )?flutter test .*--platform chrome .*{re.escape(target)}\s*$"
                )

    def test_option_imports(self):
        for path in files("src/*.rs", "libs/*.rs"):
            if path != Path("libs/base/src/config/keys.rs"):
                self.assertNotRegex(read(path), r"\bhbb_common::config::(?:keys\b|OPTION_)", str(path))


ROW = re.compile(r'\s*\("((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\),\s*')
TOKENS = re.compile(r'\\[n"]|(?<![A-Za-z0-9])(?:RustDesk|Socks5|TLS|UAC|Wayland|X11|TCP|UDP|2FA|RDP|D3D)(?![A-Za-z0-9])')


def table(path, source):
    entries = {}
    for number, line in enumerate(source.splitlines(), 1):
        if not line.lstrip().startswith("("):
            continue
        match = ROW.fullmatch(line)
        if not match or match[1] in entries:
            raise AssertionError(f"{path}:{number}: invalid or duplicate translation row")
        entries[match[1]] = match[2]
    if not entries:
        raise AssertionError(f"{path}: empty translation table")
    return entries


class Translations(unittest.TestCase):
    def test_tables(self):
        base = os.environ.get("CONTRACT_BASE", "HEAD")
        directory = Path("src/lang")
        template = directory / "template.rs"
        english = directory / "en.rs"
        master = table(template, read(template))
        en = table(english, read(english))
        self.assertFalse(any(master.values()))
        changed = set(git("diff", "--name-only", "--no-renames", base, "--", "src/lang").splitlines())
        old = set(git("ls-tree", "-r", "--name-only", base, "--", "src/lang").splitlines())
        if translations_only:
            self.assertFalse([p for p in old if p.endswith(".rs") and not Path(p).is_file()])

        def before(path, current):
            key = path.as_posix()
            if key not in old:
                return {}
            return table(path, git("show", f"{base}:{key}")) if key in changed else current

        previous = before(template, master)
        added = master.keys() - previous.keys()
        if added:
            self.assertEqual(set(list(master)[-len(added):]), added, "append new keys at the end")
        old_en = before(english, en)
        # Existing English-only documentation links are used as fallbacks.
        self.assertFalse(
            (en.keys() - master.keys()) - (old_en.keys() - previous.keys()),
            "add new English keys to template.rs and all locales",
        )
        if translations_only:
            for path in (template, english, directory / "it.rs"):
                self.assertNotIn(path.as_posix(), changed, f"{path} is maintained separately")
        for key, value in en.items():
            if old_en.get(key) != value:
                self.assertTrue(value and value != key, f"redundant English entry: {key}")

        paths = set(directory.glob("*.rs")) - {template, english}
        self.assertIn(directory / "it.rs", paths)
        for path in sorted(paths):
            with self.subTest(path=path):
                values = table(path, read(path))
                self.assertListEqual(list(values), list(master), f"{path}: keys/order differ from template")
                original = before(path, values)
                for key, value in values.items():
                    if translations_only and original.get(key):
                        self.assertEqual(value, original[key], f"{path}: {key} is already translated")
                    if not value:
                        continue
                    source = en.get(key) or key
                    self.assertEqual(value.count("{}"), source.count("{}"), f"{path}: {key}")
                    if source.startswith(("https://", "http://")):
                        self.assertEqual(value, source, f"{path}: {key}")
                    if key in added and path.name == "it.rs":
                        self.fail(f"{path}: leave {key} empty for the Italian translator")
                    if value != original.get(key):
                        self.assertEqual(
                            Counter(TOKENS.findall(value)), Counter(TOKENS.findall(source)), f"{path}: {key}"
                        )


translations_only = "--translations-only" in sys.argv
if __name__ == "__main__":
    if translations_only:
        sys.argv.remove("--translations-only")
    unittest.main()
