use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::color::Rgb;
use crate::error::{Error, Result};

const BRIGHTNESS: &str = "brightness";
const MULTI_INTENSITY: &str = "multi_intensity";
const MATCH_FRAGMENT: &str = "kbd_backlight";

/// A kernel `led-class-multicolor` device backed by the acer_keyboard module.
#[derive(Debug, Clone)]
pub struct Led {
    pub name: String,
    pub dir: PathBuf,
}

impl Led {
    /// Finds the keyboard backlight under `leds_dir`.
    ///
    /// Prefers an exact `rgb:kbd_backlight`, then any name containing
    /// `kbd_backlight`, so this keeps working if the kernel renames it.
    pub fn discover(leds_dir: &Path) -> Result<Self> {
        let entries = fs::read_dir(leds_dir).map_err(|e| {
            Error::Device(format!(
                "cannot list {}: {e}. Is the acer_keyboard module loaded?",
                leds_dir.display()
            ))
        })?;

        let mut fallback: Option<Self> = None;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.contains(MATCH_FRAGMENT) {
                continue;
            }
            let candidate = Self {
                name: name.clone(),
                dir: entry.path(),
            };
            if name == "rgb:kbd_backlight" {
                return Ok(candidate);
            }
            if fallback.is_none() {
                fallback = Some(candidate);
            }
        }

        fallback.ok_or_else(|| {
            Error::Device(format!(
                "no LED device matching *{MATCH_FRAGMENT}* in {}.\n\
                 The acer_keyboard module is not loaded or this model is unsupported.\n\
                 Try: sudo modprobe acer_keyboard",
                leds_dir.display()
            ))
        })
    }

    pub fn max_brightness(&self) -> Result<u16> {
        self.read_attr("max_brightness")?
            .trim()
            .parse::<u16>()
            .map_err(|e| Error::Device(format!("max_brightness: {e}")))
    }

    pub fn brightness(&self) -> Result<u8> {
        self.read_attr(BRIGHTNESS)?
            .trim()
            .parse::<u8>()
            .map_err(|e| Error::Device(format!("brightness: {e}")))
    }

    pub fn set_brightness(&self, value: u8) -> Result<()> {
        self.write_attr(BRIGHTNESS, &value.to_string())
    }

    pub fn color(&self) -> Result<Rgb> {
        let raw = self.read_attr(MULTI_INTENSITY)?;
        let mut channels = raw.split_whitespace().map(str::parse::<u8>);
        let (Some(r), Some(g), Some(b)) = (channels.next(), channels.next(), channels.next())
        else {
            return Err(Error::Device(format!("multi_intensity: bad value {raw:?}")));
        };
        Ok(Rgb::new(
            r.map_err(|e| Error::Device(e.to_string()))?,
            g.map_err(|e| Error::Device(e.to_string()))?,
            b.map_err(|e| Error::Device(e.to_string()))?,
        ))
    }

    pub fn set_color(&self, c: Rgb) -> Result<()> {
        self.write_attr(MULTI_INTENSITY, &format!("{} {} {}", c.r, c.g, c.b))
    }

    fn read_attr(&self, attr: &str) -> Result<String> {
        fs::read_to_string(self.dir.join(attr)).map_err(|e| self.classify(e, attr))
    }

    /// sysfs attribute writes must be a single write() call: the kernel
    /// rejects a second write to most attributes.
    ///
    /// The `set_len` afterwards keeps regular files (the test sandbox) free of
    /// trailing bytes. On sysfs it returns EINVAL and is ignored, so no extra
    /// firmware traffic happens on real hardware.
    fn write_attr(&self, attr: &str, value: &str) -> Result<()> {
        let path = self.dir.join(attr);
        let mut file = OpenOptions::new()
            .write(true)
            .open(&path)
            .map_err(|e| self.classify(e, attr))?;
        file.write_all(value.as_bytes())
            .and_then(|()| file.flush())
            .map_err(|e| self.classify(e, attr))?;
        let _ = file.set_len(value.len() as u64);
        Ok(())
    }

    fn classify(&self, e: io::Error, attr: &str) -> Error {
        let path = self.dir.join(attr);
        match e.kind() {
            io::ErrorKind::PermissionDenied => Error::Permission(format!(
                "{} is not writable by this user.\n\
                 Either run with sudo, or install the udev rule and reload:\n\
                 sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=leds",
                path.display()
            )),
            io::ErrorKind::NotFound => Error::Device(format!(
                "{} disappeared; is acer_keyboard still loaded?",
                path.display()
            )),
            _ => Error::Firmware(format!("{}: {e}", path.display())),
        }
    }
}
