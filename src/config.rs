use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::color::Rgb;
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Static,
    Theme,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Static => "static",
            Mode::Theme => "theme",
        }
    }

    pub fn parse(input: &str) -> Result<Self> {
        match input.to_ascii_lowercase().as_str() {
            "static" => Ok(Mode::Static),
            "theme" | "auto" => Ok(Mode::Theme),
            other => Err(Error::usage(format!(
                "unknown mode {other:?} (expected static or theme)"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Auto,
    Dark,
    Light,
}

impl Variant {
    pub fn parse(input: &str) -> Result<Self> {
        match input.to_ascii_lowercase().as_str() {
            "auto" => Ok(Variant::Auto),
            "dark" => Ok(Variant::Dark),
            "light" => Ok(Variant::Light),
            other => Err(Error::usage(format!(
                "unknown variant {other:?} (expected auto, dark or light)"
            ))),
        }
    }
}

/// User intent. Lives at ~/.config/acer-kbd/config.toml.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub color: Rgb,
    pub brightness: u8,
    pub last_brightness: u8,
    pub theme_index: u8,
    pub theme_variant: Variant,
    /// Minimum saturation (0-100) applied to theme colours. 0 keeps the
    /// palette exactly as DMS writes it.
    pub theme_saturation: u8,
    pub step: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Theme,
            color: Rgb::new(0xFF, 0xFF, 0xFF),
            brightness: 255,
            last_brightness: 255,
            theme_index: 4,
            theme_variant: Variant::Auto,
            theme_saturation: 0,
            step: 16,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error::Config(format!("{}: {e}", path.display()))),
        };

        let config: Self =
            toml::from_str(&text).map_err(|e| Error::Config(format!("{}: {e}", path.display())))?;
        config.validate()?;
        Ok(Some(config))
    }

    pub fn validate(&self) -> Result<()> {
        if self.theme_index > 15 {
            return Err(Error::Config(format!(
                "theme_index {} is out of range 0-15",
                self.theme_index
            )));
        }
        if self.step == 0 {
            return Err(Error::Config("step must be at least 1".into()));
        }
        if self.theme_saturation > 100 {
            return Err(Error::Config(format!(
                "theme_saturation {} is out of range 0-100",
                self.theme_saturation
            )));
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let body = toml::to_string_pretty(self)
            .map_err(|e| Error::Config(format!("cannot serialise config: {e}")))?;
        let contents = format!(
            "# acer-kbd configuration\n# Rewritten by the CLI; edit while the tool is idle.\n\n{body}"
        );
        write_atomic(path, &contents)
            .map_err(|e| Error::Persist(format!("{}: {e}", path.display())))
    }
}

/// Resolved snapshot read by the root-owned boot hook.
/// Lives at /var/lib/acer-kbd/state.toml and contains no preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub mode: Mode,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub brightness: u8,
}

impl State {
    pub fn new(mode: Mode, color: Rgb, brightness: u8) -> Self {
        Self {
            mode,
            red: color.r,
            green: color.g,
            blue: color.b,
            brightness,
        }
    }

    pub fn color(self) -> Rgb {
        Rgb::new(self.red, self.green, self.blue)
    }

    pub fn load(path: &Path) -> Result<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error::Persist(format!("{}: {e}", path.display()))),
        };
        toml::from_str(&text)
            .map(Some)
            .map_err(|e| Error::Persist(format!("{}: {e}", path.display())))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let body = toml::to_string_pretty(self)
            .map_err(|e| Error::Persist(format!("cannot serialise state: {e}")))?;
        write_atomic(path, &body).map_err(|e| Error::Persist(format!("{}: {e}", path.display())))
    }
}

/// Writes to a sibling temp file and renames, so a crash never leaves a
/// half-written configuration behind.
pub fn write_atomic(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // The name must be unique per writer: the watcher and a CLI command can
    // persist the same state file at the same instant, and a shared temp name
    // makes the loser's rename fail with ENOENT.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.{}.tmp", std::process::id(), seq));
    let tmp = path.with_file_name(name);

    let result = (|| {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        Config::default().validate().unwrap();
    }

    #[test]
    fn missing_keys_fall_back() {
        let c: Config = toml::from_str("mode = \"static\"\n").unwrap();
        assert_eq!(c.mode, Mode::Static);
        assert_eq!(c.theme_index, 4);
        assert_eq!(c.step, 16);
        c.validate().unwrap();
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let c: Config = toml::from_str("mode = \"theme\"\nfuture_option = true\n").unwrap();
        assert_eq!(c.mode, Mode::Theme);
    }

    #[test]
    fn rejects_out_of_range_theme_index() {
        let c: Config = toml::from_str("theme_index = 16\n").unwrap();
        assert!(c.validate().is_err());
    }

    #[test]
    fn rejects_zero_step() {
        let c: Config = toml::from_str("step = 0\n").unwrap();
        assert!(c.validate().is_err());
    }

    #[test]
    fn round_trips_through_toml() {
        let original = Config {
            mode: Mode::Static,
            color: Rgb::new(1, 2, 3),
            brightness: 42,
            last_brightness: 200,
            theme_index: 7,
            theme_variant: Variant::Light,
            theme_saturation: 60,
            step: 5,
        };
        let text = toml::to_string_pretty(&original).unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed.mode, original.mode);
        assert_eq!(parsed.color, original.color);
        assert_eq!(parsed.brightness, original.brightness);
        assert_eq!(parsed.theme_index, original.theme_index);
        assert_eq!(parsed.theme_variant, original.theme_variant);
        assert_eq!(parsed.step, original.step);
        assert_eq!(parsed.theme_saturation, original.theme_saturation);
    }

    #[test]
    fn state_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.toml");
        let state = State::new(Mode::Theme, Rgb::new(4, 5, 6), 128);
        state.save(&path).unwrap();
        assert_eq!(State::load(&path).unwrap(), Some(state));
        assert_eq!(State::load(&dir.path().join("nope.toml")).unwrap(), None);
    }

    #[test]
    fn atomic_writes_survive_concurrent_writers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.toml");

        let handles: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for _ in 0..25 {
                        write_atomic(&path, &format!("value = {i}\n")).unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("value = "), "corrupt: {text}");

        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temp files left: {leftovers:?}");
    }
}
