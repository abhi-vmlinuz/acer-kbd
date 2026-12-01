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

Fedora, with the module already present from the `uxf-control-center` RPM:

```sh
cargo build --release
sudo ./install.sh --mask-uxf-daemon
```

Any distribution, building the bundled module:

```sh
sudo ./install.sh --with-driver
```

Void Linux:

```sh
sudo xbps-install -S dkms base-devel cargo
# headers must match the running kernel series: the linux-headers meta package
# points at the default LTS, not at whatever uname -r reports
sudo xbps-install -S "linux$(uname -r | cut -d. -f1,2)-headers"
cargo build --release
sudo ./install.sh --with-driver
```

On Void, kernel updates trigger a DKMS rebuild through
`/etc/kernel.d/post-install/10-dkms`. To force one: `sudo xbps-reconfigure -f
linux7.3` (use your kernel series). Keep `dkms` and the matching `-headers`
package installed, or the hook has nothing to build against.

`--with-driver` loads `acer_keyboard` and its `acer_acpi` backend, then checks
that `rgb:kbd_backlight` showed up; it also lists both modules in
`/etc/modules-load.d/acer-kbd.conf` so they come back at boot. If the check
warns, retry by hand with `sudo modprobe acer_acpi` (fallback: `acer_wmi`) and
read `sudo dmesg | grep -i -e acer -e CLV`.

`install.sh --dry-run` prints every step without changing anything. Re-running
it is safe; paths are recorded once in `/var/lib/acer-kbd/install-manifest`.

Add `fish` or `bash-completion` to that list if you want tab completion to
activate. The completion files are always installed, but bash needs the
`bash-completion` package to load them, and fish needs to be installed.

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
acer-kbd theme --saturation 85 raise theme colour saturation to at least 85%
acer-kbd pick                  pick an arbitrary colour with a dialog
acer-kbd watch                 follow the theme and re-apply on change
acer-kbd presets
acer-kbd status [--json]
acer-kbd doctor
```

Exit codes: 0 ok, 2 usage/config, 3 device, 4 permission, 5 firmware write,
6 persist. Success is silent so keybindings produce no output.

### Modes

`static` writes `color` from the config. `theme` resolves colour from the DMS
palette at `~/.cache/dms/dms-colors.json`, using the ANSI slot in `theme_index`
for the active variant. `acer-kbd watch` follows both files with inotify: it
blocks in the kernel, so an idle session costs zero CPU and no wakeups, and a
wallpaper change reaches the LED in about 2 ms. It only writes to the device
when the resolved colour actually differs.

`--interval N` is not a poll rate; it is the retry period used only while the
palette directory does not exist yet, which can happen at login before DMS has
written its cache.

Theme palettes are pastel, so a slot like `bright blue` is `#E7D6FF` and two
different wallpapers can look nearly identical on the LED. `theme_saturation`
(0-100, default 0) raises every theme colour to at least that saturation while
keeping its hue and brightest channel, which makes the change readable at a
glance:

```
palette #E7D6FF   saturation 0  -> #E7D6FF   (washed out)
palette #E7D6FF   saturation 85 -> #8026FF   (same hue, visible)
palette #FFD6A7   saturation 85 -> #FF9A26
```

Set it once with `acer-kbd theme --saturation 85`; `acer-kbd watch` applies the
same rule, so following stays consistent. It has no effect in `static` mode.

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

## Shell completion

`install.sh` always installs both completion files into the standard vendor
directories:

```
bash  /usr/share/bash-completion/completions/acer-kbd
fish  /usr/share/fish/vendor_completions.d/acer-kbd.fish
```

`install -D` creates the directories if the shell packages are not present yet,
so the files are already in place when you add them. bash loads them through the
`bash-completion` package; fish loads the vendor directory natively.

To use them without installing:

```sh
source completions/acer-kbd.bash          # bash
cp completions/acer-kbd.fish ~/.config/fish/completions/acer-kbd.fish   # fish
```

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
