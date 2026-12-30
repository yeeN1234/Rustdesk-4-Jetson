"""Round-trip the manual checklist with synthetic selections in an offline browser."""

import argparse
import csv
import io
from pathlib import Path

from playwright.sync_api import sync_playwright


def run(page, width):
    case = page.locator("#trial-case")
    steps = page.locator("#trial-steps select")
    bar = page.locator("#trial-progress")
    status = page.locator("#trial-status")
    load = page.locator("#trial-load")
    total = page.locator("#trial-total")
    pending = "20 個方向 · 已填 0／148 項"
    assert total.inner_text() == pending
    assert case.locator("option").count() == 20
    labels = ["未測", "通過", "未通過", "受阻"]
    order = case.locator("option").all_text_contents()
    assert order[:2] == ["Windows A → Windows B", "Windows B → Windows A"]
    assert len(set(order)) == 20
    expected = []
    lengths = [9, 9, 6, 6] + [7, 7, 8, 7, 8, 7] * 2 + [8, 7] * 2
    for index, size in enumerate(lengths):
        case.select_option(str(index))
        assert steps.count() == size
        assert bar.evaluate("p=>p.max===%d && p.value===0" % size)
        assert page.evaluate("document.documentElement.scrollWidth") <= width + 1
        expected.extend((order[index], str(i+1), labels[index % 3 + 1] if i == 0 else labels[0])
                        for i in range(size))
        steps.first.select_option(str(index % 3 + 1))
        assert bar.evaluate("p=>p.value") == int(index % 3 == 0)
    assert total.inner_text() == "20 個方向 · 已填 20／148 項"
    assert load.is_disabled()
    with page.expect_download() as download:
        page.locator("#trial-save").click()
    assert download.value.suggested_filename == "rustdesk-nexus-trials.csv"
    body = download.value.path().read_bytes()
    assert body.startswith(b"\xef\xbb\xbf") and len(body) < 120000
    rows = list(csv.reader(io.StringIO(body.decode("utf-8-sig"))))
    assert rows[0] == ["驗收表版本", "階段", "操控端", "被控端", "序號", "測項", "結果"]
    assert len(rows) == 149 and all(len(r) == 7 for r in rows)
    assert [(r[2] + " → " + r[3], r[4], r[-1]) for r in rows[1:]] == expected
    assert all(r[0] == "Field-1" and r[1] in {"第一輪", "第二輪", "第三輪"} for r in rows[1:])
    assert not any(v.startswith(("=", "+", "-", "@")) for r in rows for v in r)

    def read(payload):
        page.locator("#trial-file").set_input_files(
            {"name": "test.csv", "mimeType": "text/csv", "buffer": payload}
        )

    read(body[:150])
    assert total.inner_text() == "20 個方向 · 已填 20／148 項"
    page.reload()
    assert total.inner_text() == pending and load.is_enabled()
    lines = body.splitlines(keepends=True)
    reordered = b"".join([lines[0], lines[2], lines[1], *lines[3:]])
    for bad in (body[:-60], body + b"extra", reordered, body.replace("未測".encode(), b"=1", 1),
                body.replace(b"Field-1", b"Field-2", 1), bytes(120001)):
        page.evaluate("document.getElementById('trial-status').removeAttribute('data-issue')")
        read(bad)
        page.wait_for_selector('#trial-status[data-issue="yes"]')
        assert total.inner_text() == pending
        assert "未載入" in status.inner_text() and load.is_enabled()
    with page.expect_file_chooser() as dialog:
        load.click()
    dialog.value.set_files({"name": "test.csv", "mimeType": "text/csv", "buffer": body})
    page.wait_for_selector('#trial-status[data-issue="no"]')
    assert total.inner_text() == "20 個方向 · 已填 20／148 項" and load.is_disabled()
    for i in reversed(range(20)):
        case.select_option(str(i))
        assert steps.first.input_value() == str(i % 3 + 1)
        assert steps.last.input_value() == "0"
    print(f"PASS {width}px, 20 directions, 148 items, offline CSV round-trip, 6 invalid inputs")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("page", nargs="?", type=Path, default=Path(__file__).with_name("field-trials.html"))
    parser.add_argument("--browser", type=Path, help="Path to a local Chromium executable")
    options = parser.parse_args()
    path = options.page.resolve(strict=True)
    assert __debug__ and path.is_file() and path.name in {"field-trials.html", "platforms.html"}
    errors = []
    with sync_playwright() as runner:
        browser = runner.chromium.launch(headless=True, executable_path=options.browser)
        context = browser.new_context(offline=True, accept_downloads=True, service_workers="block")
        ui = context.new_page()
        ui.on("pageerror", lambda _: errors.append("page error"))
        ui.on("request", lambda req: errors.append("external request")
              if req.url.startswith(("http:", "https:")) else None)
        ui.set_default_timeout(7000)
        for width, height in ((1360, 960), (912, 1100), (390, 844), (320, 660)):
            ui.set_viewport_size({"width": width, "height": height})
            ui.goto(path.as_uri())
            run(ui, width)
        context.close()
        browser.close()
        assert not errors, errors[:3]


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("This check requires Python assertions")
    main()
