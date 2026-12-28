# File paste on macOS

[macFUSE requires additional setup on Apple silicon](https://github.com/macfuse/macfuse/wiki/Getting-Started#enabling-support-for-third-party-kernel-extensions-apple-silicon-macs).
The pasteboard supplies a [temporary placeholder](item_data_provider.rs).
An [FSEvents observer](paste_observer.rs) detects the paste and starts the
[file transfer](paste_task.rs).
