#!/usr/bin/env bash
# acer-kbd installer: userspace tool, udev hook, sleep hooks.
# Works on systemd and runit hosts. Never removes packages.
set -euo pipefail

BIN_PATH=/usr/local/bin/acer-kbd
LIBEXEC_DIR=/usr/local/libexec/acer-kbd
UDEV_RULE=/etc/udev/rules.d/90-acer-kbd.rules
MODLOAD=/etc/modules-load.d/acer-kbd.conf
STATE_DIR=/var/lib/acer-kbd
MANIFEST=$STATE_DIR/install-manifest

DKMS_NAME=acer-kbd
DKMS_VERSION=1.0.0
DKMS_SRC=/usr/src/$DKMS_NAME-$DKMS_VERSION

SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
PACKAGING=$SCRIPT_DIR/packaging

ACTION=install
DRY_RUN=0
MASK_UXF=0
WITH_DRIVER=0
TMPDIR_RENDER=""

say()  { printf '%s\n' "$*"; }
step() { printf '\n== %s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die()  { printf 'error: %s\n' "$*" >&2; exit 1; }

usage() {
    cat <<'EOF'
Usage: install.sh [install|uninstall|doctor] [options]

Options:
  --dry-run           print the plan, change nothing
  --mask-uxf-daemon   stop and mask acer-control-daemon (UXF app's daemon)
  --with-driver       build and install the bundled kernel module with DKMS
  --uninstall         remove everything this script installed
  --help
EOF
}

for arg in "$@"; do
    case "$arg" in
        install|uninstall|doctor) ACTION=$arg ;;
        --dry-run) DRY_RUN=1 ;;
        --mask-uxf-daemon) MASK_UXF=1 ;;
        --with-driver) WITH_DRIVER=1 ;;
        --help|-h) usage; exit 0 ;;
        *) die "unknown argument: $arg" ;;
    esac
done

detect_init() {
    if [ -d /run/systemd/system ]; then echo systemd
    elif [ -d /run/runit ] || [ -d /etc/runit ]; then echo runit
    else echo unknown; fi
}

detect_pm() {
    if command -v dnf >/dev/null 2>&1; then echo dnf
    elif command -v xbps-install >/dev/null 2>&1; then echo xbps
    elif command -v apt >/dev/null 2>&1; then echo apt
    elif command -v pacman >/dev/null 2>&1; then echo pacman
    else echo unknown; fi
}

need_root() {
    [ "$DRY_RUN" -eq 1 ] && return 0
    [ "$(id -u)" -eq 0 ] || die "run this with sudo (or pass --dry-run)"
}

run() {
    if [ "$DRY_RUN" -eq 1 ]; then printf '  + %s\n' "$*"; else "$@"; fi
}

record() {
    [ "$DRY_RUN" -eq 1 ] && return 0
    mkdir -p "$STATE_DIR"
    grep -qxF "$1" "$MANIFEST" 2>/dev/null || printf '%s\n' "$1" >> "$MANIFEST"
}

render() {
    sed -e "s|@BIN@|$BIN_PATH|g" -e "s|@LIBEXEC@|$LIBEXEC_DIR|g" "$1" > "$2"
}

module_present() { modinfo -n acer_keyboard >/dev/null 2>&1; }

# The LED class device is registered by a backend, not by acer_keyboard itself.
led_path() {
    local path
    for path in /sys/class/leds/*kbd_backlight*; do
        [ -e "$path" ] && { printf '%s' "$path"; return 0; }
    done
    return 1
}

headers_pkg() { printf 'linux%s-headers' "$(uname -r | cut -d. -f1,2)"; }

preflight() {
    step "preflight"
    say "init:  $(detect_init)"
    say "distro: $(. /etc/os-release 2>/dev/null && echo "${PRETTY_NAME:-unknown}")"
    say "pkg:   $(detect_pm)"

    for tool in install sed udevadm; do
        command -v "$tool" >/dev/null 2>&1 || die "missing required tool: $tool"
    done

    if [ -n "${SUDO_USER:-}" ]; then
        case " $(id -nG "$SUDO_USER") " in
            *" input "*) say "invoker: $SUDO_USER (in input group)" ;;
            *) warn "$SUDO_USER is not in the input group; run: sudo usermod -aG input $SUDO_USER" ;;
        esac
    fi

    if module_present; then
        say "module: present"
    elif [ "$WITH_DRIVER" -eq 1 ]; then
        say "module: will be built from ./driver with dkms"
    else
        warn "acer_keyboard is not installed for $(uname -r)"
        case "$(detect_pm)" in
            dnf)  say "  expected from the uxf-control-center RPM, or: sudo dnf install dkms kernel-devel" ;;
            xbps) say "  sudo xbps-install -S dkms $(headers_pkg)" ;;
        esac
        say "  the CLI will still install, but the backlight stays dark until the module exists"
    fi

    if command -v systemctl >/dev/null 2>&1 &&
       systemctl is-enabled acer-control-daemon >/dev/null 2>&1; then
        warn "acer-control-daemon is enabled and will fight for the backlight"
        say "  re-run with --mask-uxf-daemon to disable it"
    fi
}

install_binary() {
    step "binary"
    local src=$SCRIPT_DIR/target/release/acer-kbd
    if [ ! -x "$src" ]; then
        if [ "$DRY_RUN" -eq 1 ]; then
            say "would build with cargo"
            return 0
        fi
        command -v cargo >/dev/null 2>&1 || die "no prebuilt binary and cargo is missing"
        say "building release binary"
        if [ -n "${SUDO_USER:-}" ]; then
            sudo -u "$SUDO_USER" cargo build --release --manifest-path "$SCRIPT_DIR/Cargo.toml"
        else
            cargo build --release --manifest-path "$SCRIPT_DIR/Cargo.toml"
        fi
    fi
    run install -D -m 0755 "$src" "$BIN_PATH"
    record "$BIN_PATH"
}

install_completions() {
    step "shell completions"
    local bash_dir=/usr/share/bash-completion/completions
    local fish_dir=/usr/share/fish/vendor_completions.d

    if [ -d "$bash_dir" ]; then
        run install -D -m 0644 "$SCRIPT_DIR/completions/acer-kbd.bash" "$bash_dir/acer-kbd"
        record "$bash_dir/acer-kbd"
        say "bash: $bash_dir/acer-kbd"
    else
        say "bash: $bash_dir missing, skipped (install bash-completion to enable)"
    fi

    if [ -d "$fish_dir" ]; then
        run install -D -m 0644 "$SCRIPT_DIR/completions/acer-kbd.fish" "$fish_dir/acer-kbd.fish"
        record "$fish_dir/acer-kbd.fish"
        say "fish: $fish_dir/acer-kbd.fish"
    else
        say "fish: $fish_dir missing, skipped (install fish to enable)"
    fi
}

install_libexec() {
    step "udev helper and sleep hook"
    mkdir -p "$TMPDIR_RENDER"
    run install -d -m 0755 "$LIBEXEC_DIR"

    render "$PACKAGING/led-setup.in" "$TMPDIR_RENDER/led-setup"
    render "$PACKAGING/acer-kbd-sleep.in" "$TMPDIR_RENDER/acer-kbd-sleep"
    [ "$DRY_RUN" -eq 1 ] || chmod 0755 "$TMPDIR_RENDER/led-setup" "$TMPDIR_RENDER/acer-kbd-sleep"

    run install -D -m 0755 "$TMPDIR_RENDER/led-setup" "$LIBEXEC_DIR/led-setup"
    record "$LIBEXEC_DIR/led-setup"

    local hooks=(
        /usr/lib/systemd/system-sleep
        /etc/elogind/system-sleep
        /usr/lib/elogind/system-sleep
    )
    for dir in "${hooks[@]}"; do
        [ -d "$dir" ] || continue
        run install -D -m 0755 "$TMPDIR_RENDER/acer-kbd-sleep" "$dir/acer-kbd"
        record "$dir/acer-kbd"
        say "sleep hook: $dir/acer-kbd"
    done

    if [ -d /etc/zzz.d/resume ]; then
        run install -D -m 0755 "$TMPDIR_RENDER/acer-kbd-sleep" /etc/zzz.d/resume/90-acer-kbd
        record "/etc/zzz.d/resume/90-acer-kbd"
        say "sleep hook: /etc/zzz.d/resume/90-acer-kbd"
    fi
}

install_rules() {
    step "udev rule and module autoload"
    {
        echo "acer_keyboard"
        # The backend registers the LED device; loading it at boot also covers
        # hosts whose udev coldplug never sees the CLV0001 platform device.
        if modinfo -n acer_acpi >/dev/null 2>&1; then
            echo "acer_acpi"
        fi
    } > "$TMPDIR_RENDER/modules-load.conf"
    run install -D -m 0644 "$TMPDIR_RENDER/modules-load.conf" "$MODLOAD"
    record "$MODLOAD"

    render "$PACKAGING/90-acer-kbd.rules.in" "$TMPDIR_RENDER/90-acer-kbd.rules"
    run install -D -m 0644 "$TMPDIR_RENDER/90-acer-kbd.rules" "$UDEV_RULE"
    record "$UDEV_RULE"

    run udevadm control --reload
    run udevadm trigger --subsystem-match=leds --action=add
}

install_state_dir() {
    step "state directory"
    run install -d -m 0775 -o root -g input "$STATE_DIR"
    if [ -f "$STATE_DIR/state.toml" ]; then
        run chown root:input "$STATE_DIR/state.toml"
        run chmod 0664 "$STATE_DIR/state.toml"
    fi
}

install_driver() {
    [ "$WITH_DRIVER" -eq 1 ] || return 0
    local led
    step "kernel module (dkms)"
    command -v dkms >/dev/null 2>&1 || die "dkms is not installed (dnf install dkms kernel-devel | xbps-install -S dkms $(headers_pkg))"

    if [ "$DRY_RUN" -eq 1 ]; then
        printf '  + cp -a %s/. %s\n' "$SCRIPT_DIR/driver" "$DKMS_SRC"
        printf '  + dkms add -m %s -v %s\n' "$DKMS_NAME" "$DKMS_VERSION"
        printf '  + dkms build/install -m %s -v %s for every installed kernel with headers\n' "$DKMS_NAME" "$DKMS_VERSION"
        printf '  + modprobe acer_keyboard\n'
        printf '  + modprobe acer_acpi   (falls back to acer_wmi)\n'
        return 0
    fi

    install -d -m 0755 "$DKMS_SRC"
    cp -a "$SCRIPT_DIR/driver/." "$DKMS_SRC/"
    record "$DKMS_SRC"

    dkms remove -m "$DKMS_NAME" -v "$DKMS_VERSION" --all >/dev/null 2>&1 || true
    dkms add -m "$DKMS_NAME" -v "$DKMS_VERSION"

    # Build for every installed kernel that has headers, not just the running
    # one: a just-updated kernel has no module until it boots, and rebooting
    # first would leave the backlight dead. Mirrors /etc/kernel.d/10-dkms.
    local kdir kver
    for kdir in /lib/modules/*; do
        kver=${kdir##*/}
        if [ ! -e "$kdir/build/include" ]; then
            say "  skipping $kver (headers not installed)"
            continue
        fi
        dkms build -m "$DKMS_NAME" -v "$DKMS_VERSION" -k "$kver" \
            || { warn "dkms build failed for $kver; check /var/lib/dkms"; continue; }
        dkms install -m "$DKMS_NAME" -v "$DKMS_VERSION" -k "$kver" \
            || warn "dkms install failed for $kver; check /var/lib/dkms"
    done
    record "@dkms $DKMS_NAME/$DKMS_VERSION"

    install -D -m 0644 "$SCRIPT_DIR/driver/acer_keyboard.conf" /etc/modprobe.d/acer-keyboard.conf
    record /etc/modprobe.d/acer-keyboard.conf

    # acer_keyboard only wires the framework; the firmware interface and the LED
    # class device come from a backend. acer_acpi (CLV0001/DCHU) wins over
    # acer_wmi when both are present, and udev may not coldplug either of them.
    if ! modprobe acer_keyboard; then
        warn "modprobe acer_keyboard failed; check dmesg"
    else
        modprobe acer_acpi || warn "modprobe acer_acpi failed; check dmesg"
        # Models without the CLV0001 interface only have the WMI backend.
        if ! led_path >/dev/null; then
            modprobe acer_wmi || warn "modprobe acer_wmi failed; check dmesg"
        fi
    fi

    if led=$(led_path); then
        say "led:    $led"
    else
        warn "no *kbd_backlight* LED appeared; the backlight will stay dark"
        say "  check: dmesg | grep -i -e acer -e CLV"
    fi
    say "module: $DKMS_NAME/$DKMS_VERSION installed for the kernels above"
}

mask_uxf() {
    [ "$MASK_UXF" -eq 1 ] || return 0
    command -v systemctl >/dev/null 2>&1 || { warn "systemctl missing, cannot mask the UXF daemon"; return 0; }
    step "masking acer-control-daemon"
    run systemctl disable --now acer-control-daemon
    run systemctl mask acer-control-daemon
    record "@masked acer-control-daemon"
}

do_install() {
    need_root
    TMPDIR_RENDER=$(mktemp -d)
    trap 'rm -rf "$TMPDIR_RENDER"' EXIT
    preflight
    install_driver
    install_binary
    install_completions
    install_libexec
    install_rules
    install_state_dir
    mask_uxf

    step "done"
    say "Try:  acer-kbd status"
    say "      acer-kbd set '#C1ADDF'"
    say "      acer-kbd doctor"
    if [ -n "${SUDO_USER:-}" ]; then
        say "Run those as $SUDO_USER, not with sudo."
    fi
}

do_uninstall() {
    need_root
    step "uninstall"
    if [ ! -f "$MANIFEST" ]; then
        say "no manifest at $MANIFEST; nothing to do"
        return 0
    fi
    local path
    while IFS= read -r path; do
        case "$path" in
            "@masked acer-control-daemon")
                command -v systemctl >/dev/null 2>&1 && {
                    run systemctl unmask acer-control-daemon || true
                    say "unmasked acer-control-daemon (re-enable it yourself if you want it)"
                }
                ;;
            "@dkms "*)
                command -v dkms >/dev/null 2>&1 && {
                    run dkms remove -m "$DKMS_NAME" -v "$DKMS_VERSION" --all || true
                    say "dkms: removed $DKMS_NAME/$DKMS_VERSION"
                }
                ;;
            *)
                if [ -e "$path" ]; then
                    run rm -rf "$path"
                    say "removed $path"
                fi
                ;;
        esac
    done < "$MANIFEST"

    command -v udevadm >/dev/null 2>&1 && run udevadm control --reload || true
    run rm -f "$MANIFEST"
    say ""
    say "Your settings are kept in ~/.config/acer-kbd and $STATE_DIR."
}

do_doctor() {
    step "environment"
    say "init:  $(detect_init)"
    say "pkg:   $(detect_pm)"
    say "module: $(module_present && echo present || echo missing)"
    say "led:   $(led_path || echo missing)"
    say "binary: $([ -x "$BIN_PATH" ] && echo "$BIN_PATH" || echo "not installed")"
    say "udev:  $([ -f "$UDEV_RULE" ] && echo installed || echo "not installed")"
    if command -v "$BIN_PATH" >/dev/null 2>&1; then
        step "acer-kbd doctor"
        "$BIN_PATH" doctor || true
    fi
}

case "$ACTION" in
    install) do_install ;;
    uninstall) do_uninstall ;;
    doctor) do_doctor ;;
esac




