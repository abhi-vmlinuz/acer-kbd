# acer-kbd — specification

Status: draft, awaiting sign-off
Target hardware: Acer Aspire A715-79G (Tongfang/Clevo `AlgAl15g53`), 1-zone RGB keyboard
Hosts: Fedora 45 (systemd, niri) and Void Linux (runit, niri)
Language: Rust 2024, no async runtime, no daemon

---

## 1. Problem

The keyboard RGB backlight is driven by an ACPI `_DSM` method on the `CLV0001`
device (UUID `93f224e4-fbdc-4bbf-add6-db71bdc0afad`). No mainline driver exists,
so on a stock kernel the EC is never told to power the LED matrix and the
backlight stays dark.

The `acer_keyboard` DKMS module (GPL-3.0, upstream `Urxfather/UXF-Control-Center`,
authors Stanly Silas and TUXEDO Computers) implements that DSM interface and
registers a standard `led-class-multicolor` device. Once it is loaded, the
firmware is fully controllable from userspace through two sysfs attributes.

`acer-kbd` is a userspace replacement for the shipped GUI + daemon. It does not
replace the kernel module.

## 2. Goals

- Control keyboard colour and brightness from the CLI, fast enough to bind to keys.
- Two colour modes only: `static` (fixed colour) and `theme` (follow the DMS/matugen palette).
- Survive cold boot and resume from suspend with the last configured colour.
- Work identically on systemd and runit hosts.
- Persist configuration on disk and read it back on every invocation.
- No resident daemon unless a mode genuinely requires one.

## 3. Non-goals

- Breathing, rainbow, wave, dance, or any firmware animation mode.
- Per-key RGB, multi-zone RGB, fan control, power profiles, telemetry.
- Reimplementing or patching the kernel driver.
- A GTK/Qt/egui application window.

## 4. Hardware contract

Discovered device, not hardcoded:

```
/sys/class/leds/<name>/brightness        u8, 0..=255, 0 = off
/sys/class/leds/<name>/multi_intensity   "R G B", each 0..=255
```

Name is resolved by globbing `/sys/class/leds/*kbd_backlight*`. On the reference
machine it is `rgb:kbd_backlight`, backed by `/devices/platform/acer_keyboard`.

Measured behaviour (2026-12-01, kernel 7.3.6-300.fc45):

| Property | Value |
| --- | --- |
| One attribute write | ~15-20 ms (two ACPI `_DSM` calls, firmware-synchronous) |
| `brightness = 0` | LEDs off |
| Colour write while brightness 0 | No visible output, no state loss |
| `max_brightness` | 255 |
| `multi_max_intensity` | 255 255 255 |
| Root-only | Attributes ship `0644 root:root` |

Implications:

- Writes are serialised and rate-limited. A key repeat at 25 Hz can outrun a
  15-20 ms write, so brightness changes are computed from a stored target and
  the compositor bind uses a 60 ms cooldown.
- No animation loop is possible at a useful frame rate. Not needed.

The kernel already applies a red `180/255` and blue `200/255` scale on the
1-zone path (`color_scaling()` in `acer_leds.h`). Whether this is a panel
balance correction or a bug is unproven; on the reference machine pure red
reads as pure red. **Default: no compensation.** A hidden env flag
`ACER_KBD_LINEARIZE=1` applies the inverse for comparison.

## 5. Architecture

```
              keybind / zenity / wofi
                        |
                   acer-kbd (user)  ------------> ~/.config/acer-kbd/config.toml
                        |                                      |
                        |  write sysfs (group input)           | resolved snapshot
                        v                                      v
              /sys/class/leds/.../           <---- /var/lib/acer-kbd/state.toml
                        ^                                      ^
                        |                                      |
             acer_keyboard.ko  <---- udev RUN+= led-setup (root, on device add)
                        ^
                        |
                 ACPI _DSM on CLV0001
```

Boot and resume never involve an init system:

| Event | Mechanism | Init-agnostic |
| --- | --- | --- |
| Module load / cold boot | udev `RUN+=` on the LED device | yes |
| Resume | kernel `.resume` callback re-sends enable + cached state | yes |
| Resume, extra safety | script in each existing sleep-hook dir | per-platform, optional |
| Theme change | `acer-kbd watch`, spawned by the compositor | yes |

`systemd-backlight@leds:*` already persists brightness on systemd. It does not
know about `multi_intensity`, so colour is always ours to restore.

## 6. Configuration

`~/.config/acer-kbd/config.toml` — user intent, source of truth.

```toml
# static | theme
mode = "theme"

# used when mode = "static"
color = "#C1ADDF"

# 0..=255, 0 = off
brightness = 255

# restored by `on`, `toggle`
last_brightness = 255

# theme palette slot, 0..=15 (matugen/DMS ANSI index)
theme_index = 4

# auto | dark | light
theme_variant = "auto"

# brightness step for up/down
step = 16
```

Missing keys fall back to defaults. Unknown keys are ignored so older binaries
survive newer configs. Invalid values are a hard error (exit 2) rather than a
silent fallback, because a silently wrong colour is worse than a refusal.

`/var/lib/acer-kbd/state.toml` — resolved snapshot for the root-level boot hook.
Written atomically on every successful change. Contains no user preferences, only
what to apply:

```toml
mode = "theme"
red = 193
green = 173
blue = 223
brightness = 255
```

First run with no config seeds values from the live hardware, so installing does
not change the current colour.

## 7. CLI

```
acer-kbd on                  restore last_brightness (default 255)
acer-kbd off                 save brightness, set 0
acer-kbd toggle
acer-kbd up [N]              + step
acer-kbd down [N]
acer-kbd set <hex|rgb()>     static colour, switches mode to static
acer-kbd brightness <0-255|N%>
acer-kbd mode <static|theme>
acer-kbd theme               palette picker (wofi, then fuzzel, then zenity)
acer-kbd theme --list        print the slots; --set N chooses one
acer-kbd pick                arbitrary colour picker (zenity --color-selection)
acer-kbd apply               re-read config, resolve, write
acer-kbd status [--json]
acer-kbd watch               follow ~/.cache/dms/dms-colors.json (long-running)
acer-kbd doctor              environment, module, permissions, config checks
acer-kbd --apply-state       internal, root only, used by udev and sleep hooks
```

Rules:

- Success is silent (exit 0, no stdout) so keybinds produce no noise.
- Errors go to stderr, one line, actionable.
- Exit codes: `0` ok, `2` bad usage/config, `3` device or module missing,
  `4` permission denied, `5` firmware write failed.
- `doctor` is the first thing to run when something is wrong.

## 8. Theme mode

Source: `~/.cache/dms/dms-colors.json`, written by DankMaterialShell after
matugen processes the wallpaper.

Relevant shape:

```json
{
  "mode": "dark",
  "dank16": {
    "color4": { "dark": "#c1addf", "light": "#6c578d", "default": "#c1addf" }
  }
}
```

Resolution:

1. variant = `theme_variant`, or `mode` when `auto`
2. colour = `dank16["color" + theme_index][variant]`, falling back to `default`
3. if the file or key is missing, keep the last resolved colour and log once

Default index is **4**. Rationale: matugen's blue slot stays saturated and
readable across wallpapers; it also matches the colour family already in use.

Palette picker renders all 16 slots of the active variant:

```
███  ansi 4   #C1ADDF  blue
```

Selection rewrites `theme_index` and re-applies immediately.

```
* 04  blue            #C1ADDF
```

`acer-kbd watch` blocks on inotify watches for the palette directory and the
config directory, then re-resolves and writes only if the colour changed.
Idle cost is zero wakeups; a change is applied in single-digit milliseconds.
Watches are per directory, so DMS's atomic temp-file rename is seen as
`IN_MOVED_TO` rather than lost. `--interval` is only the retry period while a
directory does not exist yet. Started by the compositor (`spawn-at-startup` in
niri), so it needs no service manager.

## 9. Boot, resume, and permissions

### udev

`/usr/lib/udev/rules.d/90-acer-kbd.rules`

```
ACTION=="add", SUBSYSTEM=="leds", KERNEL=="rgb:kbd_backlight", RUN+="/usr/libexec/acer-kbd/led-setup"
```

`led-setup`, run as root:

1. `chgrp input` and `chmod 0660` on `brightness` and `multi_intensity`
2. apply `/var/lib/acer-kbd/state.toml`, retrying 5 times at 50 ms
3. exit 0 even on failure, logging to the kernel log

Runs on every device registration, including after a kernel update rebuilt the
module. Covers systemd and runit identically.

### Sleep hooks

Suspend on both hosts is initiated by **DankMaterialShell's Power & sleep panel**
through the logind D-Bus `Suspend()` call: systemd-logind on Fedora, elogind on
Void. That means the logind sleep-hook mechanism is the one that fires, and zzz
or acpid hooks are irrelevant on these machines (acpid is not in the path).

Verified in elogind `src/sleep/sleep.c`: hooks are read from `SYSTEM_SLEEP_PATH`
(`/usr/lib/elogind/system-sleep`) and from `PKGSYSCONFDIR "/system-sleep"`
(`/etc/elogind/system-sleep`).

Installed only into directories that already exist:

| Dir | Owner | Relevance here |
| --- | --- | --- |
| `/usr/lib/systemd/system-sleep/acer-kbd` | systemd-logind | Fedora |
| `/etc/elogind/system-sleep/acer-kbd` | elogind | Void |
| `/usr/lib/elogind/system-sleep/acer-kbd` | elogind | Void, alternate |
| `/etc/zzz.d/resume/90-acer-kbd` | zzz | only if the dir exists |

Each runs `acer-kbd --apply-state` after resume. The kernel callback normally
makes this a no-op, so a missing hook degrades to "still works, one less
safety net".

### Privileges

- Daily CLI runs as the user; the only privileged surface is two sysfs attributes
  writable through group `input`.
- No setuid binary, no polkit rule, no unix socket daemon.
- `--apply-state` refuses to run if the state file is not root-owned or is
  group/world writable.

## 10. Installer

`install.sh` with `install` (default), `uninstall`, `doctor`, and flags
`--dry-run`, `--no-driver`, `--with-boot-service`.

Detection, all reported before any mutation:

| Probe | Source |
| --- | --- |
| init | `/run/systemd/system` → systemd; `/run/runit` or `/etc/runit` → runit |
| distro | `/etc/os-release` `ID` |
| package manager | `dnf` / `xbps` / `apt` / `pacman` |
| DKMS | `command -v dkms` |
| kernel headers | `/lib/modules/$(uname -r)/build` |
| existing module | `modinfo acer_keyboard`, `dkms status` |
| conflicting owner | `rpm -q uxf-control-center`, `xbps-query`, `pacman -Q` |

Behaviour:

- Never auto-removes a package. If a foreign `acer_keyboard` is installed, it
  stops and prints the exact commands.
- Every step is idempotent. Every mutation is recorded in
  `/var/lib/acer-kbd/install-manifest` so `uninstall` can reverse precisely.
- `--dry-run` prints the full plan and touches nothing.
- Prerequisite gaps print one copy-pasteable command per package manager:

```
Fedora: sudo dnf install dkms kernel-devel
Void:   sudo xbps-install -S dkms linux-headers
```

### Driver ownership (phase B, optional)

The repo vendors `driver/` from upstream unchanged, GPL-3.0, original headers
intact, with our own `dkms.conf` at version `1.0.0`.

Phase A keeps the upstream RPM installed and only masks their daemon, so DKMS
keeps rebuilding. Phase B removes the RPM, installs ours, and reloads. The old
`.ko` remains in `/lib/modules` until ours is built, so there is no unbootable
window. Rollback is reinstalling the RPM.

## 11. Security

- Validate and clamp every value before writing. Never interpolate input into a
  path or a shell command.
- Pickers are spawned with an argument vector, never a shell string.
- State file ownership and mode are checked before the privileged apply path.
- State file writes are atomic (`write` to temp + `rename`).
- No secrets. No network. No telemetry.

## 12. Failure modes

| Symptom | Behaviour |
| --- | --- |
| Module not loaded | exit 3, print `modprobe acer_keyboard` and the DKMS hint |
| LED device absent but module loaded | exit 3, `doctor` explains the probe path |
| Permission denied | exit 4, print the udev reload commands |
| Firmware write fails | exit 5, config unchanged, boot hook retries next boot |
| `dms-colors.json` missing | theme mode keeps last colour, logs once |
| Picker binary missing | next picker in the chain, then a usage error with the `set` hint |

## 13. Testing

Unit (no hardware, paths injected through a `Paths` struct with an env override):

- hex / `rgb()` parsing, all clamp boundaries
- config round-trip, missing keys, unknown keys, invalid values
- ANSI resolution across dark, light, auto, and missing keys
- off/on/toggle preserving `last_brightness`
- up/down arithmetic at 0 and 255
- palette formatting and selection parsing
- atomic state write

Integration:

- fake sysfs tree in a temp dir, assert exact bytes written
- fake `dms-colors.json`, assert re-resolution on change
- installer `--dry-run` on both init layouts (synthetic root)

Live (manual, documented in `TESTING.md`):

1. `acer-kbd doctor` on Fedora and on Void
2. cold boot shows configured colour at the login screen
3. suspend/resume shows configured colour
4. theme change with `acer-kbd watch` running
5. kernel update rebuilds DKMS and the colour returns

## 14. Milestones

| # | Deliverable |
| --- | --- |
| M0 | cargo crate, `Paths` abstraction, errors, `status`, `doctor` |
| M1 | sysfs read/write, clamp, `on/off/toggle/up/down/set/brightness` |
| M2 | config + state persistence, `apply`, atomic writes, first-run seeding |
| M3 | DMS JSON parser, ANSI resolution, `theme` palette picker, `pick` |
| M4 | `watch` inotify follower |
| M5 | `install.sh`, udev rule, `led-setup`, manifest, uninstall, dry-run |
| M6 | sleep hooks for systemd, elogind, zzz |
| M7 | niri binds, `TESTING.md`, cold-boot and suspend verification |
| M8 | phase B driver vendoring (optional, after M7 passes) |

## 15. Open items

- Fn+Space: whether the EC reports a key event at all. Blocks native keybinding
  only; chord fallback works regardless.
- Whether the kernel red/blue scaling is intentional. Cosmetic only.
- Void host access for end-to-end verification.
- DMS owns suspend on both hosts (logind/elogind D-Bus), so "suspend via DMS"
  is the only path worth testing. A suspend from `systemctl suspend` or
  `loginctl suspend` is equivalent.
