use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::color::{ANSI_NAMES, Rgb};
use crate::config::Variant;
use crate::error::{Error, Result};

/// Reader for DankMaterialShell's matugen output.
///
/// Shape, for reference:
/// ```json
/// { "mode": "dark",
///   "dank16": { "color4": { "dark": "#c1addf", "light": "#6c578d",
///                          "default": "#c1addf" } } }
/// ```
#[derive(Debug)]
pub struct Palette {
    root: Value,
}

impl Palette {
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .map_err(|e| Error::Device(format!("theme source {}: {e}", path.display())))?;
        let root: Value = serde_json::from_str(&text)
            .map_err(|e| Error::Device(format!("theme source {}: {e}", path.display())))?;
        Ok(Self { root })
    }

    /// The variant the theme is currently rendered in.
    pub fn current_variant(&self) -> Variant {
        match self.root.get("mode").and_then(Value::as_str) {
            Some("light") => Variant::Light,
            _ => Variant::Dark,
        }
    }

    pub fn resolve_variant(&self, requested: Variant) -> Variant {
        match requested {
            Variant::Auto => self.current_variant(),
            other => other,
        }
    }

    /// ANSI slot `index` (0-15) for the given variant, with a `default`
    /// fallback and a cross-variant fallback as a last resort.
    pub fn ansi(&self, index: u8, variant: Variant) -> Option<Rgb> {
        let variant = self.resolve_variant(variant);
        let slot = self.root.get("dank16")?.get(format!("color{index}"))?;

        let key = match variant {
            Variant::Light => "light",
            _ => "dark",
        };

        for candidate in [key, "default", "dark", "light"] {
            if let Some(text) = slot.get(candidate).and_then(Value::as_str)
                && let Ok(rgb) = Rgb::parse(text)
            {
                return Some(rgb);
            }
        }
        None
    }

    /// All sixteen slots for one variant, dropping any that cannot be parsed.
    pub fn ansi_all(&self, variant: Variant) -> Vec<(u8, &'static str, Rgb)> {
        (0..16u8)
            .filter_map(|i| {
                self.ansi(i, variant)
                    .map(|c| (i, ANSI_NAMES[i as usize], c))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn palette(json: &str) -> (tempfile::TempDir, Palette) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dms-colors.json");
        let mut f = fs::File::create(&path).unwrap();
        f.write_all(json.as_bytes()).unwrap();
        let p = Palette::load(&path).unwrap();
        (dir, p)
    }

    const SAMPLE: &str = r##"{
      "mode": "dark",
      "dank16": {
        "color4": { "dark": "#c1addf", "light": "#6c578d", "default": "#c1addf" },
        "color6": { "dark": "#75eb8f", "light": "#236531" },
        "color9": { "default": "#abcdef" },
        "color10": { "dark": "#010203" }
      }
    }"##;

    #[test]
    fn resolves_auto_to_theme_mode() {
        let (_d, p) = palette(SAMPLE);
        assert_eq!(p.current_variant(), Variant::Dark);
        assert_eq!(p.resolve_variant(Variant::Auto), Variant::Dark);
    }

    #[test]
    fn reads_the_requested_slot() {
        let (_d, p) = palette(SAMPLE);
        assert_eq!(p.ansi(4, Variant::Auto), Some(Rgb::new(0xC1, 0xAD, 0xDF)));
        assert_eq!(p.ansi(4, Variant::Light), Some(Rgb::new(0x6C, 0x57, 0x8D)));
        assert_eq!(p.ansi(6, Variant::Dark), Some(Rgb::new(0x75, 0xEB, 0x8F)));
    }

    #[test]
    fn missing_variant_falls_back_to_default() {
        let (_d, p) = palette(SAMPLE);
        // color9 only has "default", so either variant resolves through it.
        assert_eq!(p.ansi(9, Variant::Light), Some(Rgb::new(0xAB, 0xCD, 0xEF)));
        assert_eq!(p.ansi(9, Variant::Dark), Some(Rgb::new(0xAB, 0xCD, 0xEF)));
    }

    #[test]
    fn missing_variant_falls_back_to_other_side() {
        let (_d, p) = palette(SAMPLE);
        // color10 only has "dark"; light mode borrows it rather than failing.
        assert_eq!(p.ansi(10, Variant::Light), Some(Rgb::new(1, 2, 3)));
    }

    #[test]
    fn out_of_range_slot_is_none() {
        let (_d, p) = palette(SAMPLE);
        assert_eq!(p.ansi(15, Variant::Auto), None);
    }

    #[test]
    fn lists_every_parseable_slot() {
        let (_d, p) = palette(SAMPLE);
        let all = p.ansi_all(Variant::Dark);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].0, 4);
        assert_eq!(all[0].1, "blue");
    }

    #[test]
    fn missing_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Palette::load(&dir.path().join("nope.json")).is_err());
    }

    #[test]
    fn malformed_json_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.json");
        fs::write(&path, "{not json").unwrap();
        assert!(Palette::load(&path).is_err());
    }
}
