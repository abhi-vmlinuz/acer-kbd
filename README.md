# acer-kbd

Keyboard RGB backlight control for the Acer Aspire A715-79G (Tongfang
AlgAl15g53) on Linux. Static colours, theme-following colours from
DankMaterialShell, and backlight brightness, driven from the shell or from
keybindings.

The kernel side is a DKMS module that exposes the standard LED class device
`/sys/class/leds/rgb:kbd_backlight`. Everything in this repo talks to that
device; nothing here needs a daemon, a service manager, or a GUI toolkit.

## Requirements

- The `acer_keyboard` module, built from `driver/` with DKMS. Install it with
  `install.sh --with-driver` or build it yourself (see below).
- `wofi` (or `fuzzel`) for the palette picker, `zenity` for the colour dialog.
  Both are optional; `acer-kbd set '#RRGGBB'` works without either.
- A user in the `input` group, which the udev hook grants write access to.

## Install

The installer detects systemd or runit, writes a udev rule, a `led-setup`
helper and the sleep hook for whichever suspend stack exists, and records every
path in `/var/lib/acer-kbd/install-manifest`. `--dry-run` prints the full plan
without changing anything, and re-running it is safe.

### Fedora

If the `uxf-control-center` RPM already provides the module, keep it and just
add the userspace side:

```sh
cargo build --release
sudo ./install.sh --mask-uxf-daemon
```

To drop the RPM and run the bundled driver instead, remove the package first,
then install. Order matters, the module tree must not have two owners:

```sh
sudo systemctl unmask acer-control-daemon
sudo dnf remove uxf-control-center
sudo dnf install dkms          # dnf treats dkms as an orphan of the RPM
sudo ./install.sh --with-driver
```

### Void Linux

Void has no package for the upstream control centre, so the bundled driver is
the normal path. Void uses runit and elogind, which the installer handles
without any extra flags:

```sh
sudo xbps-install -S dkms linux-headers base-devel cargo wofi zenity
git clone git@github.com:abhi-vmlinuz/acer-kbd.git
cd acer-kbd
cargo build --release
sudo ./install.sh --with-driver
```

Notes for Void:

- `linux-headers` must match the kernel series you boot. For `linux-lts` it is
  `linux-lts-headers`, and so on.
- Header packages are required before DKMS can build. Install them, then run
  `sudo xbps-reconfigure -f linux6.12` (your series) to force a rebuild.
- Kernel updates rebuild DKMS modules through Void's kernel hooks. Check with
  `dkms status` after an update.
- Module autoload uses `/etc/modules-load.d/acer-kbd.conf`, which Void reads
  natively.
- Add yourself to the `input` group, then log out and back in:
  `sudo usermod -aG input "$USER"`.
- Suspend: the installer writes `/usr/lib/elogind/system-sleep/acer-kbd` if that
  directory exists. The driver's own resume callback does the real work, so a
  missing hook only costs a colour refresh.
- `wofi` and `zenity` are optional. Without them, use `acer-kbd set`,
  `acer-kbd theme --list` and `acer-kbd theme --set N`.

If you ever copied the upstream binaries onto a runit box, delete the D-Bus
activation file. There is no systemd unit to mask, so D-Bus would start the old
daemon directly and it would take the LED back:

```sh
sudo rm -f /usr/share/dbus-1/system-services/io.github.stanlysilas.AcerControl.service
```

### Any distribution

```sh
sudo ./install.sh --with-driver
```

Then reboot, or install the module for every kernel you have:

```sh
sudo dkms autoinstall -m acer-kbd -v 1.0.0
dkms status
```

## Usage

```
acer-kbd on                    restore the last brightness
acer-kbd off                   turn the backlight off
acer-kbd toggle
acer-kbd up [N] / down [N]     change brightness by N steps
acer-kbd set '#C1ADDF'         static colour (hex, rgb(), or a preset name)
acer-kbd brightness 128        set brightness directly (0-255 or N%)
acer-kbd mode static|theme
acer-kbd theme                 pick a colour from the current DMS palette
acer-kbd theme --list          print the slots, star the active one
acer-kbd theme --set 4         select a slot without the picker
acer-kbd pick                  pick an arbitrary colour with a dialog
acer-kbd watch                 follow the theme and re-apply on change
acer-kbd presets
acer-kbd status [--json]
acer-kbd doctor
```

Exit codes: 0 ok, 2 usage/config, 3 device, 4 permission, 5 firmware write,
6 persist. Success is silent so keybindings produce no output.

### Modes

`static` writes `color` from the config. `theme` resolves colour from the
current DankMaterialShell palette at `~/.cache/dms/dms-colors.json`, using the
ANSI slot in `theme_index` for the active variant. A theme change is picked up
by `acer-kbd watch`, which polls once per second and only writes when the
resolved colour actually changes.

### Keybindings (niri)

Numpad keysyms are distinct from the main block, so these do not shadow
`Slash`, `asterisk`, `Minus` or `plus`:

```kdl
binds {
    Mod+KP_Divide   repeat=false    { spawn "acer-kbd" "on"; }
    Mod+KP_Multiply repeat=false    { spawn "acer-kbd" "off"; }
    Mod+KP_Subtract cooldown-ms=60  { spawn "acer-kbd" "down"; }
    Mod+KP_Add      cooldown-ms=60  { spawn "acer-kbd" "up"; }
}
```

One firmware write costs 15 to 20 ms, so the stepping binds use a cooldown to
stay under the rate the embedded controller tolerates.

## Persistence

- `~/.config/acer-kbd/config.toml` holds user intent (mode, colour, slot,
  brightness).
- `/var/lib/acer-kbd/state.toml` holds the resolved colour and brightness,
  written whenever the tool changes something.
- A udev rule runs `/usr/local/libexec/acer-kbd/led-setup` when the LED device
  appears. It fixes permissions and re-applies the state file. Because udev
  handles this, cold boot restore works the same on systemd and runit.
- Resume is handled by the kernel driver's own resume callback; the installed
  sleep hook (`/usr/lib/systemd/system-sleep/acer-kbd` on systemd,
  `/etc/elogind/system-sleep/acer-kbd` on elogind) is a second layer.

## Troubleshooting

**`dkms install` says a module is already installed at version 0.1.0.**
A distribution package shipped the same module names and left its `.ko` files
in `/lib/modules/*/extra/`. The installer clears those and passes `--force`, so
re-run `sudo ./install.sh --with-driver`. If you are doing it by hand, delete
`/lib/modules/*/extra/acer_{keyboard,wmi,acpi,io}.ko*` first.

**`dkms status` lists the module for one kernel only.**
Builds are per kernel. Run `sudo dkms autoinstall -m acer-kbd -v 1.0.0`; it
builds for every kernel that has headers installed.

**`acer-kbd` exits 3, no LED device.**
The module is not loaded. Check `lsmod | grep acer_keyboard` and `dmesg | grep
acer_keyboard`. On a fresh install, reboot or `sudo modprobe acer_keyboard`.

**`acer-kbd doctor` exits 4, permission denied.**
The udev rule has not run for this boot. `sudo udevadm control --reload` then
`sudo udevadm trigger --subsystem-match=leds --action=add`, and confirm your
user is in the `input` group.

**The daemon takes the colour back.**
`acer-control-daemon` is still running. On systemd: `systemctl mask --now
acer-control-daemon`. On runit, remove its D-Bus activation file as described
above.

## Uninstall

```sh
sudo ./install.sh uninstall
```

Removes only what the manifest lists, removes the DKMS registration if the
installer added it, and unmasks `acer-control-daemon` if it had been masked.
User config and the state directory are kept.

## The driver

`driver/` is the `acer_keyboard` DKMS module from
[UXF-Control-Center](https://github.com/Urxfather/UXF-Control-Center) by Stanly
Silas, which builds on TUXEDO Computers' keyboard driver. It is vendored
unchanged except for `dkms.conf`, which renames the DKMS package to `acer-kbd`
and sets version 1.0.0 so it does not collide with a distribution package.

Licensed GPL-3.0, same as this project.

## Tests

```sh
cargo test
```

Unit tests cover colour parsing, the palette parser, and config handling. The
integration suite drives the built binary against a fake sysfs tree through
`ACER_KBD_ROOT`, so it never touches real hardware.
