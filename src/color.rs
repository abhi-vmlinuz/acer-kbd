use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

pub const ANSI_NAMES: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright black",
    "bright red",
    "bright green",
    "bright yellow",
    "bright blue",
    "bright magenta",
    "bright cyan",
    "bright white",
];

/// The nine preset swatches offered by `acer-kbd presets`.
pub const PRESETS: [(&str, Rgb); 9] = [
    ("red", Rgb::new(0xFF, 0x00, 0x00)),
    ("orange", Rgb::new(0xFF, 0x7A, 0x00)),
    ("amber", Rgb::new(0xFF, 0xC1, 0x07)),
    ("green", Rgb::new(0x00, 0xFF, 0x66)),
    ("cyan", Rgb::new(0x00, 0xE5, 0xFF)),
    ("blue", Rgb::new(0x3B, 0x82, 0xF6)),
    ("violet", Rgb::new(0x8B, 0x5C, 0xF6)),
    ("magenta", Rgb::new(0xFF, 0x2D, 0x95)),
    ("white", Rgb::new(0xFF, 0xFF, 0xFF)),
];

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Push saturation up to at least `min_percent`, keeping hue and value.
    ///
    /// Desktop palettes are pastel: DMS hands out colours like `#E7D6FF` where
    /// the hue is barely present. On an LED that reads as white-ish, and two
    /// different wallpapers look almost identical. Raising saturation keeps the
    /// theme's hue while making the change legible at a glance.
    pub fn boost_saturation(self, min_percent: u8) -> Self {
        let target = f32::from(min_percent.min(100)) / 100.0;
        if target == 0.0 {
            return self;
        }

        let (r, g, b) = (
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;

        // Black and neutral greys have no hue to amplify.
        if max == 0.0 || delta == 0.0 {
            return self;
        }
        if delta / max >= target {
            return self;
        }

        let spread = target * max;
        let scale = spread / delta;
        let base = max - spread;
        let channel = |c: f32| (base + (c - min) * scale).clamp(0.0, 1.0);
        Self::new(
            (channel(r) * 255.0).round() as u8,
            (channel(g) * 255.0).round() as u8,
            (channel(b) * 255.0).round() as u8,
        )
    }

    /// Accepts `#RGB`, `#RRGGBB`, `RRGGBB`, `rgb(r, g, b)` and `r,g,b`.
    pub fn parse(input: &str) -> Result<Self> {
        let s = input.trim();
        let lower = s.to_ascii_lowercase();

        if let Some(rest) = lower.strip_prefix("rgb(") {
            let rest = rest
                .strip_suffix(')')
                .ok_or_else(|| Error::usage(format!("unterminated {input:?}")))?;
            return Self::parse_triplet(rest, input);
        }

        let hex = s.strip_prefix('#').unwrap_or(s);
        if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let mut it = hex.chars();
            let d = |c: char| c.to_digit(16).map(|v| (v * 17) as u8);
            let (r, g, b) = (
                d(it.next().unwrap()),
                d(it.next().unwrap()),
                d(it.next().unwrap()),
            );
            if let (Some(r), Some(g), Some(b)) = (r, g, b) {
                return Ok(Self::new(r, g, b));
            }
        }
        if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let v = u32::from_str_radix(hex, 16).expect("validated hex");
            return Ok(Self::new(
                ((v >> 16) & 0xFF) as u8,
                ((v >> 8) & 0xFF) as u8,
                (v & 0xFF) as u8,
            ));
        }
        if s.contains(',') {
            return Self::parse_triplet(s, input);
        }

        Err(Error::usage(format!(
            "cannot parse colour {input:?} (use #RRGGBB or rgb(r,g,b))"
        )))
    }

    fn parse_triplet(body: &str, original: &str) -> Result<Self> {
        let parts: Vec<&str> = body.split(',').map(str::trim).collect();
        if parts.len() != 3 {
            return Err(Error::usage(format!(
                "expected three channels in {original:?}"
            )));
        }
        let mut out = [0u8; 3];
        for (slot, part) in out.iter_mut().zip(parts) {
            *slot = part.parse::<u8>().map_err(|_| {
                Error::usage(format!("channel {part:?} is not 0-255 in {original:?}"))
            })?;
        }
        Ok(Self::new(out[0], out[1], out[2]))
    }

    /// Percent of full scale, rounded down, for display only.
    pub fn percent(self) -> u8 {
        let luma = (u16::from(self.r) + u16::from(self.g) + u16::from(self.b)) / 3;
        (luma * 100 / 255) as u8
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

struct RgbVisitor;

impl Visitor<'_> for RgbVisitor {
    type Value = Rgb;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a colour string like \"#C1ADDF\"")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<Rgb, E> {
        Rgb::parse(v).map_err(|e| E::custom(e.to_string()))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_str(RgbVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boost_raises_pastel_saturation_and_keeps_the_brightest_channel() {
        let pastel = Rgb::new(0xE7, 0xD6, 0xFF);
        let boosted = pastel.boost_saturation(85);
        assert_eq!(boosted.b, 0xFF, "the max channel must not move");
        assert!(
            boosted.r < pastel.r,
            "a pale blue should lose red when saturated"
        );
        assert_eq!(boosted.to_hex().len(), 7);
    }

    #[test]
    fn boost_leaves_saturated_colours_alone() {
        let red = Rgb::new(0xFF, 0x00, 0x00);
        assert_eq!(red.boost_saturation(85), red);
    }

    #[test]
    fn boost_is_off_at_zero_and_skips_greys() {
        let pastel = Rgb::new(0xE7, 0xD6, 0xFF);
        assert_eq!(pastel.boost_saturation(0), pastel);
        let grey = Rgb::new(0x80, 0x80, 0x80);
        assert_eq!(grey.boost_saturation(90), grey);
    }

    #[test]
    fn parses_hex_forms() {
        assert_eq!(Rgb::parse("#C1ADDF").unwrap(), Rgb::new(193, 173, 223));
        assert_eq!(Rgb::parse("c1addf").unwrap(), Rgb::new(193, 173, 223));
        assert_eq!(Rgb::parse("#fff").unwrap(), Rgb::new(255, 255, 255));
        assert_eq!(Rgb::parse("#08f").unwrap(), Rgb::new(0x00, 0x88, 0xFF));
    }

    #[test]
    fn parses_rgb_forms() {
        assert_eq!(Rgb::parse("rgb(255, 0, 0)").unwrap(), Rgb::new(255, 0, 0));
        assert_eq!(Rgb::parse("1,2,3").unwrap(), Rgb::new(1, 2, 3));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(Rgb::parse("").is_err());
        assert!(Rgb::parse("#gggggg").is_err());
        assert!(Rgb::parse("rgb(1,2)").is_err());
        assert!(Rgb::parse("rgb(300,0,0)").is_err());
        assert!(Rgb::parse("hello").is_err());
    }

    #[test]
    fn round_trips_through_display() {
        let c = Rgb::new(1, 2, 3);
        assert_eq!(Rgb::parse(&c.to_string()).unwrap(), c);
    }

    #[test]
    fn serde_is_a_hex_string() {
        let toml_src = "color = \"#010203\"\n";
        #[derive(serde::Deserialize)]
        struct Holder {
            color: Rgb,
        }
        let h: Holder = toml::from_str(toml_src).unwrap();
        assert_eq!(h.color, Rgb::new(1, 2, 3));
    }
}
