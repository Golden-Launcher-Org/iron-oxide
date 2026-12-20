# SESSION 2 — Infinix Hot 30i launcher crash: investigation report (Phase 1)

Symptom: on the Infinix Hot 30i (X669, Android 12), pressing **any** launcher
button closes the app silently ~1 second later. The Galaxy A12 runs the same
APK fine.

## What the app already records when it dies

The engine's crash tooling was built for exactly this failure mode and is
installed before any UI runs (`android_main.rs:260` — `exit_reports::install`):

| File (inside the app's files dir) | Contains | Produced when |
|---|---|---|
| `performance/last-rust-panic.txt` | panic message + **full Rust backtrace** | any Rust panic (hook in `exit_reports.rs:221`) |
| `performance/android-exits.json` | device fingerprint (SDK, ABI, manufacturer, model, hardware) + **OS-recorded exit reasons** (ANR/crash/signal + the faulting process) | JNI collection of the OS ExitInfo (Android 11+; the Infinix is 12 ✓) |
| `performance/previous-session.json` / `current-session.json` | the diagnostic session: last phase, last handled error, last log lines | continuously |
| `android-error.txt` | the last handled launcher error | `fail()` |

These are the **decisive evidence** and they are already on the Infinix.

## How to pull them from the Infinix

The installed APK is a debug build, so `adb run-as` works:

```sh
adb shell run-as dev.horizonlab.horizonandroid ls files/performance
adb shell run-as dev.horizonlab.horizonandroid cat files/performance/last-rust-panic.txt
adb shell run-as dev.horizonlab.horizonandroid cat files/performance/android-exits.json
adb shell run-as dev.horizonlab.horizonandroid cat files/performance/previous-session.json
adb logcat -d -s Horizon RustStdoutStderr AndroidRuntime DEBUG > infinix.log
```

(Adjust the package id if the build used a different application id. The
launcher's own file manager can also copy `performance/` to shared storage.)

## Code-level findings so far

1. **The panic hook and exit collection are correct and device-agnostic**
   (`exit_reports.rs`): a Rust panic writes a backtrace to disk *before*
   aborting; the OS exit reason is collected through JNI with the device
   fingerprint. A native (driver) crash appears in `android-exits.json` with
   the signal and faulting library instead.
2. **The release profile does not set `panic = "abort"`** (`Cargo.toml`
   `[profile.release]`: opt-level 3, thin LTO, no panic setting) — so Rust
   panics unwind and *should* leave `last-rust-panic.txt`. The absence of
   that file after the Infinix crash would therefore point at a **native**
   crash (GPU driver / JNI / NDK) rather than Rust.
3. **The launcher home page redraw path is defensive**: the only division in
   the progress UI is guarded (`progress.total > 0`), the install lock is
   poison-safe (`unwrap_or_else(into_inner)`), and the diagnostics heartbeat
   uses `try_lock` with drop-on-busy.
4. **Upstream comparison**: upstream Horizon-Android is at the exact commit
   the fork forked from (`5ad955a`, v1.0.2) — there are no upstream device
   fixes to pull; the fork's launcher delta is the 1.12.2 additions only.
5. **Device delta worth noting**: the Hot 30i is a 90 Hz display with a
   Unisoc/Mali-G57 GPU; the A12 is 60 Hz with a PowerVR GPU. A crash that
   happens ~1 s after any interaction (i.e. at the next UI frame) on one GPU
   driver and not the other fits a **native GLES/Vulkan driver crash during
   the first redraw after new draw calls** — this is exactly what
   `android-exits.json` will confirm (signal + faulting `libGLES_mali.so` /
   `libvulkan…`). The launcher already has renderer modes (Vulkan,
   Vulkan-compatibility, OpenGL ES experimental) to test that hypothesis by
   hand in Settings.

## What was removed per request

The "ARCHIVING SOON • MOVING TO DIAMOND LAUNCHER" migration banner and its
Discord button were removed from the launcher home page
(`launcher_pages.rs`); the bento card now uses the freed space (hero card
geometry is unchanged, so the working A12 layout is preserved). The
`Action::Discord` handler stays (the support page still uses it).

## Next step (Phase 2)

Pull the four files above from the Infinix and read them. The fix will then
be one of: a Rust panic fix (from the backtrace), a renderer-mode default or
feature gating for the Mali-G57/Unisoc combination (from the exit reason),
or a JNI/lifecycle fix if the exit reason points at the OS killing the
process.
