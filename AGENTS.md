# RustDesk

- Keep client-only code in `libs/base`. The server shares the `libs/hbb_common` submodule. Review the full commit range before changing its pin.
- Keep fixes local to the affected path. Preserve behavior when a feature is off or unsupported. Before finishing, remove unrelated edits and report which existing paths changed and why. Test observable behavior against the failing case.
- Ask before adding state or changing a lifecycle to handle an unreported edge case. Document a clean failure as a known limit. Prioritize crashes, data loss, security and user reports.
- Reuse the existing Tokio runtime. Move blocking work off the executor. Never hide a new runtime or call `block_on` from async code.
- Release builds normally write `debug` and above to disk. Use `trace!` for routine per-frame, per-packet or peer-driven events and `hbb_common::throttled_log!` for recurring faults.

## Platform boundaries

- Do not run `flutter_rust_bridge_codegen` locally. CI pins the tools. Hand-write the Web counterpart in `flutter/lib/web/bridge.dart`. Native sessions run in Rust. Web sessions run in a separate, untracked JS client. Flag any work needed there and distinguish a stub from a working implementation.
- Android custom builds rename app packages. Invoke app callbacks through Kotlin-provided objects.
- Test peers on loopback with public registration disabled. Keep credentials, IDs and private logs out of artifacts.

## Translation work

Use `python3 .github/scripts/check_contracts.py --translations-only` before committing. The Italian translator owns `it.rs`. Use sentence case for new English labels and preserve established acronyms.
