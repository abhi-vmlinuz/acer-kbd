use std::env;
use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::color::Rgb;
use crate::config::{Config, Mode, State, Variant};
use crate::error::{Error, Result};
use crate::led::Led;
use crate::paths::Paths;
use crate::theme::Palette;
use crate::watch::Watcher;

/// Orchestrates the three pieces: user config, the LED device, and the
/// resolved state snapshot the boot hook reads.
pub struct App {
    pub paths: Paths,
    pub led: Led,
    pub config: Config,
}

/// Everything `status` needs, so formatting stays out of the logic.
#[derive(Debug)]
pub struct Status {
    pub device: String,
    pub brightness: u8,
    pub max_brightness: u16,
    pub color: Rgb,
    pub configured: Rgb,
    pub mode: Mode,
    pub theme_index: u8,
    pub theme_variant: Variant,
    pub theme_variant_resolved: Variant,
    pub theme_resolved: Option<Rgb>,
    pub theme_warning: Option<String>,
    pub config_path: String,
    pub state_path: String,
}

#[derive(Debug)]
pub struct Check {
    pub name: &'static str,
    pub ok: bool,
    pub detail: String,
}

impl App {
    pub fn open_default() -> Result<Self> {
        Self::open(Paths::resolve()?)
    }

    pub fn open(paths: Paths) -> Result<Self> {
        let led = Led::discover(&paths.leds_dir)?;
        let config = match Config::load(&paths.config_file())? {
            Some(config) => config,
            None => {
                // First run: adopt whatever the hardware is showing so that
                // installing never changes the current colour. Also write the
                // state snapshot so boot restore works from the start.
                let config = Self::seed(&led);
                config.save(&paths.config_file())?;
                if let Err(e) =
                    State::new(config.mode, config.color, config.brightness).save(&paths.state_path)
                {
                    // Not fatal: the directory is created by the installer,
                    // and the udev hook re-applies on the next boot anyway.
                    eprintln!("acer-kbd: {e}");
                }
                config
            }
        };
        Ok(Self { paths, led, config })
    }

    fn seed(led: &Led) -> Config {
        let color = led.color().unwrap_or(Rgb::new(0xFF, 0xFF, 0xFF));
        let brightness = led.brightness().unwrap_or(255);
        Config {
            mode: Mode::Static,
            color,
            brightness,
            last_brightness: if brightness == 0 { 255 } else { brightness },
            ..Config::default()
        }
    }

    fn save_config(&self) -> Result<()> {
        self.config.save(&self.paths.config_file())
    }

    fn persist_state(&self, color: Rgb) -> Result<()> {
        State::new(self.config.mode, color, self.config.brightness).save(&self.paths.state_path)
    }

    /// Colour the keyboard should show right now, plus an optional warning
    /// when theme mode had to fall back.
    pub fn resolve_color(&self) -> (Rgb, Option<String>) {
        if self.config.mode == Mode::Static {
            return (self.config.color, None);
        }

        match Palette::load(&self.paths.theme_path) {
            Ok(palette) => match palette.ansi(self.config.theme_index, self.config.theme_variant) {
                Some(color) => (color.boost_saturation(self.config.theme_saturation), None),
                None => (
                    self.fallback_color(),
                    Some(format!(
                        "theme slot {} missing, keeping last colour",
                        self.config.theme_index
                    )),
                ),
            },
            Err(e) => (
                self.fallback_color(),
                Some(format!("{e}; keeping last colour")),
            ),
        }
    }

    fn fallback_color(&self) -> Rgb {
        State::load(&self.paths.state_path)
            .ok()
            .flatten()
            .map(State::color)
            .unwrap_or(self.config.color)
    }

    /// `auto` resolved against the theme file, defaulting to dark when the
    /// file is unavailable.
    pub fn effective_variant(&self) -> Variant {
        match self.config.theme_variant {
            Variant::Auto => Palette::load(&self.paths.theme_path)
                .map(|p| p.current_variant())
                .unwrap_or(Variant::Dark),
            other => other,
        }
    }

    /// Writes brightness then colour. Two firmware writes, ~100 ms total.
    pub fn apply_all(&self) -> Result<Rgb> {
        let (color, warning) = self.resolve_color();
        self.led.set_brightness(self.config.brightness)?;
        self.led.set_color(color)?;
        self.persist_state(color)?;
        if let Some(w) = warning {
            eprintln!("acer-kbd: {w}");
        }
        Ok(color)
    }

    pub fn set_color(&mut self, color: Rgb) -> Result<()> {
        self.config.mode = Mode::Static;
        self.config.color = color;
        self.save_config()?;
        // Colour only: the kernel re-sends the cached brightness itself.
        self.led.set_color(color)?;
        self.persist_state(color)
    }

    pub fn set_mode(&mut self, mode: Mode) -> Result<Rgb> {
        self.config.mode = mode;
        self.save_config()?;
        self.apply_all()
    }

    /// Stores the chosen palette slot and applies it. Mode becomes `theme`
    /// because picking from the palette is what theme mode means.
    pub fn set_theme_index(&mut self, index: u8) -> Result<Rgb> {
        if index > 15 {
            return Err(Error::usage(format!(
                "ANSI slot {index} is out of range 0-15"
            )));
        }
        self.config.mode = Mode::Theme;
        self.config.theme_index = index;
        self.save_config()?;
        let (color, warning) = self.resolve_color();
        self.led.set_color(color)?;
        self.persist_state(color)?;
        if let Some(w) = warning {
            eprintln!("acer-kbd: {w}");
        }
        Ok(color)
    }

    /// Minimum saturation applied to theme colours, 0-100.
    pub fn set_theme_saturation(&mut self, percent: u8) -> Result<Rgb> {
        if percent > 100 {
            return Err(Error::usage(format!(
                "saturation {percent} is out of range 0-100"
            )));
        }
        self.config.theme_saturation = percent;
        self.save_config()?;
        if self.config.mode != Mode::Theme {
            return Ok(self.config.color);
        }
        let (color, warning) = self.resolve_color();
        self.led.set_color(color)?;
        self.persist_state(color)?;
        if let Some(w) = warning {
            eprintln!("acer-kbd: {w}");
        }
        Ok(color)
    }

    pub fn set_brightness(&mut self, value: u8) -> Result<u8> {
        self.led.set_brightness(value)?;
        self.config.brightness = value;
        if value > 0 {
            self.config.last_brightness = value;
        }
        self.save_config()?;
        let (color, _) = self.resolve_color();
        self.persist_state(color)?;
        Ok(value)
    }

    /// Reads the live brightness so key-repeat and external changes agree.
    pub fn adjust_brightness(&mut self, steps: i16) -> Result<u8> {
        let current = self.led.brightness().unwrap_or(self.config.brightness);
        let delta = i16::from(self.config.step).saturating_mul(steps);
        let target = (i16::from(current) + delta).clamp(0, 255) as u8;
        self.set_brightness(target)
    }

    pub fn off(&mut self) -> Result<()> {
        let current = self.led.brightness().unwrap_or(self.config.brightness);
        if current > 0 {
            self.config.last_brightness = current;
        }
        self.led.set_brightness(0)?;
        self.config.brightness = 0;
        self.save_config()?;
        let (color, _) = self.resolve_color();
        self.persist_state(color)
    }

    pub fn on(&mut self) -> Result<u8> {
        let target = if self.config.last_brightness == 0 {
            255
        } else {
            self.config.last_brightness
        };
        self.set_brightness(target)
    }

    pub fn toggle(&mut self) -> Result<()> {
        let current = self.led.brightness().unwrap_or(self.config.brightness);
        if current == 0 {
            self.on().map(|_| ())
        } else {
            self.off()
        }
    }

    pub fn status(&self) -> Result<Status> {
        let (resolved, warning) = self.resolve_color();
        let theme_resolved = if self.config.mode == Mode::Theme {
            Some(resolved)
        } else {
            None
        };

        Ok(Status {
            device: self.led.name.clone(),
            brightness: self.led.brightness()?,
            max_brightness: self.led.max_brightness().unwrap_or(255),
            color: self.led.color()?,
            configured: resolved,
            mode: self.config.mode,
            theme_index: self.config.theme_index,
            theme_variant: self.config.theme_variant,
            theme_variant_resolved: self.effective_variant(),
            theme_resolved,
            theme_warning: warning,
            config_path: self.paths.config_file().display().to_string(),
            state_path: self.paths.state_path.display().to_string(),
        })
    }

    pub fn doctor(&self) -> Vec<Check> {
        let mut checks = Vec::new();

        checks.push(Check {
            name: "device",
            ok: true,
            detail: format!("{} at {}", self.led.name, self.led.dir.display()),
        });

        checks.push(self.permission_check());

        let config_file = self.paths.config_file();
        checks.push(Check {
            name: "config",
            ok: config_file.exists(),
            detail: format!("{}", config_file.display()),
        });

        let state_ok = self.paths.state_path.exists();
        checks.push(Check {
            name: "state",
            ok: state_ok,
            detail: if state_ok {
                self.paths.state_path.display().to_string()
            } else {
                format!(
                    "{} missing; boot restore disabled until the udev hook runs",
                    self.paths.state_path.display()
                )
            },
        });

        checks.push(match Palette::load(&self.paths.theme_path) {
            Ok(p) => Check {
                name: "theme source",
                ok: true,
                detail: format!(
                    "{} ({} variant)",
                    self.paths.theme_path.display(),
                    match p.current_variant() {
                        Variant::Light => "light",
                        _ => "dark",
                    }
                ),
            },
            Err(e) => Check {
                name: "theme source",
                ok: false,
                detail: format!("{e} (theme mode will keep the last colour)"),
            },
        });

        let picker = ["wofi", "fuzzel", "zenity"]
            .iter()
            .find(|bin| which(bin).is_some())
            .map(|bin| (*bin).to_owned());
        checks.push(Check {
            name: "picker",
            ok: picker.is_some(),
            detail: picker.unwrap_or_else(|| "none of wofi/fuzzel/zenity found".into()),
        });

        checks.push(Check {
            name: "init",
            ok: true,
            detail: detect_init(),
        });

        checks
    }

    fn permission_check(&self) -> Check {
        // Try a read-only open with write intent without touching firmware.
        let target = self.led.dir.join("brightness");
        match std::fs::OpenOptions::new().write(true).open(&target) {
            Ok(_) => Check {
                name: "permissions",
                ok: true,
                detail: format!("{} is writable", target.display()),
            },
            Err(e) => Check {
                name: "permissions",
                ok: false,
                detail: format!("{}: {e}", target.display()),
            },
        }
    }
}

/// Re-applies the theme colour whenever the palette or the config changes.
///
/// Polling instead of inotify: DMS rewrites the palette atomically, both files
/// are a few hundred bytes, and one stat per second costs nothing. Errors are
/// reported once and retried, so a missing LED during suspend is not fatal.
pub fn watch(paths: &Paths, retry: Duration) -> Result<()> {
    let mut watcher = Watcher::new()?;
    let mut last: Option<Rgb> = None;
    let mut complained = false;

    let theme_dir = paths
        .theme_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let config_dir = paths.config_dir.clone();

    loop {
        // Both directories are watched before blocking. A missing one is
        // normal at login, before DMS or the first run has created it.
        if !watcher.add(&theme_dir) || !watcher.add(&config_dir) {
            thread::sleep(retry);
            continue;
        }

        if let Err(e) = watch_tick(paths, &mut last) {
            if !complained {
                eprintln!("acer-kbd: watch: {e}");
                complained = true;
            }
        } else {
            complained = false;
        }

        let len = match watcher.wait() {
            Ok(len) => len,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                if !complained {
                    eprintln!("acer-kbd: watch: {e}");
                    complained = true;
                }
                thread::sleep(retry);
                continue;
            }
        };

        if !watcher.relevant(len) {
            continue;
        }

        if let Err(e) = watch_tick(paths, &mut last) {
            if !complained {
                eprintln!("acer-kbd: watch: {e}");
                complained = true;
            }
        } else {
            complained = false;
        }
    }
}

fn watch_tick(paths: &Paths, last: &mut Option<Rgb>) -> Result<()> {
    let config = Config::load(&paths.config_file())?.unwrap_or_default();

    let color = if config.mode == Mode::Static {
        config.color
    } else {
        let palette = Palette::load(&paths.theme_path)?;
        let Some(color) = palette
            .ansi(config.theme_index, config.theme_variant)
            .map(|c| c.boost_saturation(config.theme_saturation))
        else {
            return Ok(());
        };
        color
    };
    if *last == Some(color) {
        return Ok(());
    }

    let led = Led::discover(&paths.leds_dir)?;
    led.set_color(color)?;
    let brightness = led.brightness().unwrap_or(config.brightness);
    State::new(config.mode, color, brightness).save(&paths.state_path)?;
    *last = Some(color);
    Ok(())
}

/// Root-only path used by the udev hook and the sleep hooks.
///
/// No ownership check on the state file: udev already grants group `input`
/// write access to the same attributes, so this escalates nothing a session
/// user could not already do. The kernel clamps and validates the values, and
/// the tool re-validates them on read.
pub fn apply_state(paths: &Paths) -> Result<()> {
    let Some(state) = State::load(&paths.state_path)? else {
        return Ok(());
    };

    let led = Led::discover(&paths.leds_dir)?;
    led.set_brightness(state.brightness)?;
    led.set_color(state.color())?;
    Ok(())
}

pub fn which(bin: &str) -> Option<std::path::PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(bin))
        .find(|candidate| candidate.is_file())
}

pub fn detect_init() -> String {
    if Path::new("/run/systemd/system").is_dir() {
        "systemd".into()
    } else if Path::new("/run/runit").is_dir() || Path::new("/etc/runit").is_dir() {
        "runit".into()
    } else {
        "unknown".into()
    }
}
