# ScreenCraft 0.4.0 — TDD RED: global shortcuts and resident lifecycle

Target: supplied ScreenCraft-master.zip, source version 0.3.2, archive commit comment `1326a89b075fdac8bbcc688455c651fdd34286df`.

This is a test-only overlay, NOT a new release. Apply in the repository root. The included `tests/x11_fixture.py` is the original fixture byte for byte; `tests/run.sh` retains all original commands and appends the new suite. Production sources, Cargo manifest and lockfile remain unchanged. No new Cargo or Python dependencies.

## Target behavior and proposed test contract

- `screencraft`: unchanged one-shot behavior; no resident hotkey grabs.
- `screencraft --listen`: resident foreground, no initial screenshot; SIGINT (Ctrl+C) / SIGTERM clean exit and ungrab.
- `screencraft --daemon`: background mode, return success only after successful complete registration; detach stdio so the invoking command returns.
- `screencraft --stop`: stop only the intended session's verified ScreenCraft resident; no signal to unrelated processes. One resident per graphical session; one-shot remains available concurrently.
- X11: event-driven passive key grabs; no polling or global input logging. Ignore auto-repeat, handle Caps/Num Lock variants. Release grabs on exit. All-or-nothing startup on conflicting configured shortcuts; never steal existing grabs or change desktop shortcut settings.
- Wayland: use supported compositor facilities only, otherwise explicit unsupported diagnostic and nonzero exit; do not pretend Xwayland grabs are global Wayland shortcuts. Preserve existing one-shot portal capture. No root, evdev, desktop keybinding modifications or permission bypass.
- Readiness protocol for test automation: stderr exact line `screencraft: ready` (case-insensitive comparison in tests), only after all grabs have succeeded and the event loop can accept work. No stdout protocol changes for MCP.
- Default keymap proposal (configurable; no Print Screen): Ctrl+Shift+F9 capture saved crop/default primary; F10 full primary; F11 set crop; F12 window picker. Bind each to existing capture actions. Keep interactive cancellation nonfatal. A newly saved crop applies to the next capture without restarting.
- Add optional `[shortcuts]` INI section with keys `capture`, `full`, `crop`, `window`; unspecified shortcuts use defaults. Legacy top-level config remains compatible; duplicate effective bindings and unknown keys in shortcut expressions fail at listener startup. Do not write to config during normal registration or capture. When updating crop/directory, retain unrelated config entries and section structure.
- Conflicting resident/action switches must be rejected (e.g. --listen --daemon, --listen --window, --stop --full).
- ECO: block on event sources, no resident image buffers; coarse smoke-test ceiling <5% of one CPU during 2s idle, not a performance target. Target practically zero idle CPU; later benchmark CPU/RSS and key-to-save latency.
- Optional per-user service/autostart: never install/enable by default, no system service/root; validate on a real graphical login separately. This test suite deliberately does not install services.

## Run

Python 3.11+ standard library, Xvfb, libX11, libXtst, libXrandr; supplied Linux binary also uses existing system libraries. All X11 fixtures use separate Xvfb displays, isolated temporary HOME, XDG config/runtime/data and a deliberately unavailable session DBus socket. No real desktop shortcuts modified. Tests execute the actual binary, send real XTest events, validate PNG signature/CRC/DEFLATE/dimensions and inspect actual X11 grabs. No actual compositor portal success test in this overlay.

```sh
# RED: against original bundled executable
python3 tests/shortcuts_test.py bin/screencraft
# GREEN later: build 0.4.0 from sources, then run all suites
./tests/run.sh
```

Existing tests hardcode 0.3.2 in integration.py, install_test.py and possibly other locations; update expected release-version strings when bumping package metadata in GREEN, not in this RED overlay. Do not weaken existing tests.

## RED evidence

16 test methods: 2 PASS (independent fixture real key + collision and existing one-shot PNG), 14 failing methods, 18 unittest failure records including subtests, exit 1. Expected reasons: unknown resident switches, missing help entries and new config section. See RED.log. No test harness error was reported. This establishes pre-implementation failure only; positive execution of new behavior, actual idle performance, supported Wayland portal and optional service remain unverified. No full legacy suite run in this stage. Source identity checked against the uploaded archive for 20 src files plus Cargo.toml and Cargo.lock (22 total).

## GREEN follow-up

Implement minimal code to pass tests; add unit parser tests and platform-specific checks; validate both release binaries and existing X11, Wayland/mock portal, MCP, installation suites. Add service/autostart integration tests and session lifecycle tests before claiming those features. Check shutdown during active capture/overlay, stale runtime artifacts and session identity, and repeat registration after error. Only then change published release to 0.4.0. No premature green claims.
