//! End-to-end tests that drive the real binary against a fake sysfs tree.
//!
//! `ACER_KBD_ROOT` redirects leds, config, state and theme source into a
//! temporary directory, so nothing here touches the actual hardware.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use tempfile::TempDir;

struct Sandbox {
    _dir: TempDir,
    root: PathBuf,
}

impl Sandbox {
    fn new(brightness: &str, color: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let led = root.join("leds").join("rgb:kbd_backlight");
        fs::create_dir_all(&led).unwrap();
        fs::write(led.join("brightness"), format!("{brightness}\n")).unwrap();
        fs::write(led.join("max_brightness"), "255\n").unwrap();
        fs::write(led.join("multi_intensity"), format!("{color}\n")).unwrap();
        Self { _dir: dir, root }
    }

    fn led(&self) -> PathBuf {
        self.root.join("leds").join("rgb:kbd_backlight")
    }

    fn brightness(&self) -> String {
        fs::read_to_string(self.led().join("brightness"))
            .unwrap()
            .trim()
            .to_string()
    }

    fn color(&self) -> String {
        fs::read_to_string(self.led().join("multi_intensity"))
            .unwrap()
            .trim()
            .to_string()
    }

    fn config(&self) -> String {
        fs::read_to_string(self.root.join("config").join("config.toml")).unwrap_or_default()
    }

    fn state(&self) -> String {
        fs::read_to_string(self.root.join("var").join("state.toml")).unwrap_or_default()
    }

    fn write_theme(&self, json: &str) {
        let dir = self.root.join("cache").join("dms");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("dms-colors.json"), json).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_acer-kbd"))
            .env("ACER_KBD_ROOT", &self.root)
            .env_remove("XDG_CONFIG_HOME")
            .args(args)
            .output()
            .expect("binary runs")
    }

    fn ok(&self, args: &[&str]) -> Output {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "acer-kbd {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }
}

const THEME: &str = r##"{
  "mode": "dark",
  "dank16": {
    "color4": { "dark": "#c1addf", "light": "#6c578d", "default": "#c1addf" }
  }
}"##;

fn rgb(text: &str) -> (u8, u8, u8) {
    let v: Vec<u8> = text
        .split_whitespace()
        .map(|p| p.parse().unwrap())
        .collect();
    (v[0], v[1], v[2])
}

#[test]
fn first_run_seeds_from_live_hardware_without_changing_it() {
    let box_ = Sandbox::new("255", "50 27 145");
    box_.ok(&["status"]);

    assert_eq!(box_.brightness(), "255");
    assert_eq!(box_.color(), "50 27 145");

    let config = box_.config();
    assert!(config.contains("mode = \"static\""), "config: {config}");
    assert!(config.contains("#321B91"), "config: {config}");
}

#[test]
fn set_fixes_a_static_colour() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.ok(&["set", "#FF0000"]);

    assert_eq!(box_.color(), "255 0 0");
    assert!(box_.config().contains("mode = \"static\""));
    assert!(box_.config().contains("#FF0000"));
}

#[test]
fn set_accepts_preset_names() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.ok(&["set", "cyan"]);
    assert_eq!(box_.color(), "0 229 255");
}

#[test]
fn off_then_on_restores_the_previous_brightness() {
    let box_ = Sandbox::new("180", "10 20 30");
    box_.ok(&["status"]); // seed config

    box_.ok(&["off"]);
    assert_eq!(box_.brightness(), "0");

    box_.ok(&["on"]);
    assert_eq!(box_.brightness(), "180");
    assert!(box_.state().contains("brightness = 180"));
}

#[test]
fn toggle_flips_between_off_and_last() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.ok(&["status"]);

    box_.ok(&["toggle"]);
    assert_eq!(box_.brightness(), "0");

    box_.ok(&["toggle"]);
    assert_eq!(box_.brightness(), "255");
}

#[test]
fn up_and_down_move_by_one_step() {
    let box_ = Sandbox::new("0", "0 0 0");
    box_.ok(&["status"]); // seed; step defaults to 16

    box_.ok(&["up"]);
    assert_eq!(box_.brightness(), "16");

    box_.ok(&["up", "2"]);
    assert_eq!(box_.brightness(), "48");

    box_.ok(&["down"]);
    assert_eq!(box_.brightness(), "32");
}

#[test]
fn brightness_clamps_at_the_edges() {
    let box_ = Sandbox::new("250", "0 0 0");
    box_.ok(&["status"]);

    box_.ok(&["up", "5"]);
    assert_eq!(box_.brightness(), "255");

    box_.ok(&["brightness", "0"]);
    box_.ok(&["down"]);
    assert_eq!(box_.brightness(), "0");
}

#[test]
fn brightness_accepts_percentages() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.ok(&["status"]);

    box_.ok(&["brightness", "50%"]);
    assert_eq!(box_.brightness(), "128");

    box_.ok(&["brightness", "100%"]);
    assert_eq!(box_.brightness(), "255");
}

#[test]
fn theme_mode_pulls_the_configured_ansi_slot() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.write_theme(THEME);

    box_.ok(&["mode", "theme"]);
    assert_eq!(rgb(&box_.color()), (0xC1, 0xAD, 0xDF));
    assert!(box_.state().contains("mode = \"theme\""));
    assert!(box_.state().contains("red = 193"));
}

#[test]
fn theme_mode_without_a_theme_file_keeps_working() {
    let box_ = Sandbox::new("255", "1 2 3");
    box_.ok(&["status"]); // seed static colour 1 2 3

    // No dms-colors.json: theme mode falls back to the last resolved colour.
    let out = box_.run(&["mode", "theme"]);
    assert!(out.status.success());
    assert_eq!(box_.color(), "1 2 3");
    assert!(String::from_utf8_lossy(&out.stderr).contains("keeping last colour"));
}

#[test]
fn apply_state_writes_the_snapshot() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.ok(&["status"]);
    box_.ok(&["set", "#00FF00"]);
    box_.ok(&["brightness", "64"]);

    // Wipe the hardware, as if the module had just reloaded.
    fs::write(box_.led().join("brightness"), "255").unwrap();
    fs::write(box_.led().join("multi_intensity"), "255 255 255").unwrap();

    box_.ok(&["--apply-state"]);
    assert_eq!(box_.brightness(), "64");
    assert_eq!(box_.color(), "0 255 0");
}

#[test]
fn status_json_is_machine_readable() {
    let box_ = Sandbox::new("255", "50 27 145");
    let out = box_.ok(&["status", "--json"]);
    let text = String::from_utf8(out.stdout).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).expect("valid json");

    assert_eq!(value["brightness"], 255);
    assert_eq!(value["color"], "#321B91");
    assert_eq!(value["mode"], "static");
    assert_eq!(value["device"], "rgb:kbd_backlight");
}

#[test]
fn doctor_reports_a_healthy_sandbox() {
    let box_ = Sandbox::new("255", "50 27 145");
    box_.write_theme(THEME);
    box_.ok(&["status"]);

    let out = box_.ok(&["doctor"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("[ok  ] device"));
    assert!(text.contains("[ok  ] theme source"));
}

#[test]
fn missing_device_is_exit_code_three() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_acer-kbd"))
        .env("ACER_KBD_ROOT", dir.path())
        .arg("status")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
}

#[test]
fn unknown_command_is_exit_code_two() {
    let box_ = Sandbox::new("255", "0 0 0");
    let out = box_.run(&["frobnicate"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn bad_colour_is_exit_code_two() {
    let box_ = Sandbox::new("255", "0 0 0");
    let out = box_.run(&["set", "not-a-colour"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn presets_lists_the_swatches() {
    let box_ = Sandbox::new("255", "0 0 0");
    let out = box_.ok(&["presets"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("magenta"));
    assert!(text.contains("#FF2D95"));
}

#[test]
fn theme_set_applies_the_slot_and_switches_mode() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.write_theme(THEME);

    box_.ok(&["theme", "--set", "4"]);
    assert_eq!(rgb(&box_.color()), (0xC1, 0xAD, 0xDF));
    assert!(box_.config().contains("mode = \"theme\""));
    assert!(box_.config().contains("theme_index = 4"));
}

#[test]
fn theme_list_marks_the_active_slot() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.write_theme(THEME);
    box_.ok(&["status"]);

    let out = box_.ok(&["theme", "--list"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("* 04"), "listing: {text}");
    assert!(text.contains("#C1ADDF"), "listing: {text}");
}

#[test]
fn theme_set_rejects_a_slot_above_fifteen() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.write_theme(THEME);

    let out = box_.run(&["theme", "--set", "16"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn theme_saturation_strengthens_a_pale_palette_colour() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.write_theme(THEME);

    box_.ok(&["theme", "--set", "4"]);
    assert_eq!(rgb(&box_.color()), (0xC1, 0xAD, 0xDF));

    box_.ok(&["theme", "--saturation", "85"]);
    let (r, g, b) = rgb(&box_.color());
    assert_eq!(b, 0xDF, "the brightest channel must not move");
    assert!(r < 0xC1 && g < 0xAD, "pale channels should drop: {r} {g}");
    assert!(box_.config().contains("theme_saturation = 85"));
}

#[test]
fn theme_saturation_rejects_values_above_one_hundred() {
    let box_ = Sandbox::new("255", "0 0 0");
    box_.write_theme(THEME);

    let out = box_.run(&["theme", "--saturation", "150"]);
    assert_eq!(out.status.code(), Some(2));
}
