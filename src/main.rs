use std::process::ExitCode;
use std::time::Duration;

use acer_kbd::app::{App, detect_init, which};
use acer_kbd::color::{PRESETS, Rgb};
use acer_kbd::config::{Config, Mode, Variant};
use acer_kbd::error::{Error, Result};
use acer_kbd::paths::Paths;
use acer_kbd::picker::{self, Entry};
use acer_kbd::theme::Palette;

const USAGE: &str = "\
acer-kbd — keyboard RGB backlight control for Acer/Tongfang laptops

Usage:
  acer-kbd on                     restore the last brightness
  acer-kbd off                    turn the backlight off
  acer-kbd toggle                 switch between on and off
  acer-kbd up [N]                 raise brightness by N steps (default 1)
  acer-kbd down [N]               lower brightness by N steps
  acer-kbd set <colour|preset>    fix a colour (#RRGGBB, rgb(), or a preset name)
  acer-kbd brightness <0-255|N%>  set brightness directly
  acer-kbd mode <static|theme>    choose the colour source
  acer-kbd theme                  pick a colour from the current DMS palette
  acer-kbd theme --list           print the palette slots and exit
  acer-kbd theme --set <0-15>     select a palette slot without the picker
  acer-kbd theme --saturation N   raise theme colour saturation to at least N%
  acer-kbd pick                   pick an arbitrary colour with a dialog
  acer-kbd watch                  follow the theme and re-apply when it changes
  acer-kbd presets                list the built-in swatches
  acer-kbd apply                  re-read the config and push it to the hardware
  acer-kbd status [--json]        show what the hardware and config currently are
  acer-kbd doctor                 check device, permissions, config and theme source

  acer-kbd --apply-state          internal: used by the udev and sleep hooks
  acer-kbd --version

Exit codes: 0 ok, 2 usage/config, 3 device, 4 permission, 5 firmware, 6 persist
";

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("acer-kbd: {e}");
            ExitCode::from(e.exit_code())
        }
    }
}

fn run() -> Result<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first().map(String::as_str) else {
        print!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };

    match command {
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        "-v" | "--version" | "version" => {
            println!("acer-kbd {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        "--apply-state" => {
            acer_kbd::app::apply_state(&Paths::resolve()?)?;
            Ok(ExitCode::SUCCESS)
        }
        "on" => {
            let mut app = App::open_default()?;
            app.on()?;
            Ok(ExitCode::SUCCESS)
        }
        "off" => {
            let mut app = App::open_default()?;
            app.off()?;
            Ok(ExitCode::SUCCESS)
        }
        "toggle" => {
            let mut app = App::open_default()?;
            app.toggle()?;
            Ok(ExitCode::SUCCESS)
        }
        "up" => {
            let mut app = App::open_default()?;
            app.adjust_brightness(parse_count(&args)?)?;
            Ok(ExitCode::SUCCESS)
        }
        "down" => {
            let mut app = App::open_default()?;
            let count = parse_count(&args)?;
            app.adjust_brightness(-count)?;
            Ok(ExitCode::SUCCESS)
        }
        "set" => {
            let value = args
                .get(1)
                .ok_or_else(|| Error::usage("set needs a colour or preset name"))?;
            let color = resolve_color_arg(value)?;
            let mut app = App::open_default()?;
            app.set_color(color)?;
            Ok(ExitCode::SUCCESS)
        }
        "brightness" => {
            let value = args
                .get(1)
                .ok_or_else(|| Error::usage("brightness needs a value"))?;
            let level = parse_brightness(value)?;
            let mut app = App::open_default()?;
            app.set_brightness(level)?;
            Ok(ExitCode::SUCCESS)
        }
        "mode" => {
            let value = args
                .get(1)
                .ok_or_else(|| Error::usage("mode needs static or theme"))?;
            let mode = Mode::parse(value)?;
            let mut app = App::open_default()?;
            app.set_mode(mode)?;
            Ok(ExitCode::SUCCESS)
        }
        "theme" => {
            let paths = Paths::resolve()?;
            let palette = Palette::load(&paths.theme_path)?;
            let config = Config::load(&paths.config_file())?.unwrap_or_default();
            let variant = match config.theme_variant {
                Variant::Auto => palette.current_variant(),
                other => other,
            };
            let entries: Vec<Entry> = palette
                .ansi_all(variant)
                .into_iter()
                .map(|(index, name, color)| Entry { index, name, color })
                .collect();

            if args.iter().any(|a| a == "--list") {
                for entry in &entries {
                    let marker = if entry.index == config.theme_index {
                        "*"
                    } else {
                        " "
                    };
                    println!("{marker} {}", entry.plain());
                }
                return Ok(ExitCode::SUCCESS);
            }

            let mut app = App::open(paths)?;
            if let Some(i) = args.iter().position(|a| a == "--set") {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| Error::usage("theme --set needs a slot 0-15"))?;
                let index = raw
                    .parse::<u8>()
                    .map_err(|_| Error::usage(format!("slot {raw:?} must be 0-15")))?;
                app.set_theme_index(index)?;
                return Ok(ExitCode::SUCCESS);
            }

            if let Some(i) = args.iter().position(|a| a == "--saturation") {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| Error::usage("theme --saturation needs 0-100"))?;
                let percent = raw
                    .parse::<u8>()
                    .map_err(|_| Error::usage(format!("saturation {raw:?} must be 0-100")))?;
                app.set_theme_saturation(percent)?;
                return Ok(ExitCode::SUCCESS);
            }

            if let Some(index) = picker::choose_entry(&entries)? {
                app.set_theme_index(index)?;
            }
            Ok(ExitCode::SUCCESS)
        }
        "pick" => {
            let mut app = App::open_default()?;
            if let Some(color) = picker::choose_color()? {
                app.set_color(color)?;
            }
            Ok(ExitCode::SUCCESS)
        }
        "watch" => {
            let paths = Paths::resolve()?;
            let interval = parse_interval(&args)?;
            acer_kbd::app::watch(&paths, interval)?;
            Ok(ExitCode::SUCCESS)
        }
        "presets" => {
            for (name, color) in PRESETS {
                println!("{name:8} {color}");
            }
            Ok(ExitCode::SUCCESS)
        }
        "apply" => {
            let app = App::open_default()?;
            app.apply_all()?;
            Ok(ExitCode::SUCCESS)
        }
        "status" => {
            let app = App::open_default()?;
            let status = app.status()?;
            if args.iter().any(|a| a == "--json") {
                println!("{}", status_json(&status));
            } else {
                print_status(&status);
            }
            Ok(ExitCode::SUCCESS)
        }
        "doctor" => doctor(),
        other => Err(Error::usage(format!(
            "unknown command {other:?}\n\n{USAGE}"
        ))),
    }
}

fn doctor() -> Result<ExitCode> {
    let app = App::open_default()?;
    let checks = app.doctor();
    let mut failed_permission = false;
    let mut failed_other = false;

    for check in &checks {
        let mark = if check.ok { "ok  " } else { "FAIL" };
        println!("[{mark}] {:<14} {}", check.name, check.detail);
        if !check.ok {
            if check.name == "permissions" {
                failed_permission = true;
            } else {
                failed_other = true;
            }
        }
    }
    println!("\ninit detected: {}", detect_init());

    if failed_permission {
        return Ok(ExitCode::from(4));
    }
    if failed_other {
        return Ok(ExitCode::from(3));
    }
    Ok(ExitCode::SUCCESS)
}

fn parse_count(args: &[String]) -> Result<i16> {
    match args.get(1) {
        None => Ok(1),
        Some(raw) => {
            raw.parse::<i16>().ok().filter(|n| *n > 0).ok_or_else(|| {
                Error::usage(format!("step count {raw:?} must be a positive integer"))
            })
        }
    }
}

fn parse_interval(args: &[String]) -> Result<Duration> {
    let raw = match args.iter().position(|a| a == "--interval") {
        Some(i) => args.get(i + 1).map(String::as_str),
        None => None,
    };
    let Some(raw) = raw else {
        return Ok(Duration::from_secs(2));
    };
    let seconds = raw
        .parse::<u64>()
        .ok()
        .filter(|n| (1..=3600).contains(n))
        .ok_or_else(|| Error::usage(format!("interval {raw:?} must be seconds, 1-3600")))?;
    Ok(Duration::from_secs(seconds))
}

fn parse_brightness(raw: &str) -> Result<u8> {
    if let Some(percent) = raw.strip_suffix('%') {
        let value = percent
            .trim()
            .parse::<u16>()
            .map_err(|_| Error::usage(format!("bad percentage {raw:?}")))?;
        if value > 100 {
            return Err(Error::usage(format!("percentage {raw:?} is above 100")));
        }
        return Ok(((u32::from(value) * 255 + 50) / 100) as u8);
    }
    raw.trim()
        .parse::<u8>()
        .map_err(|_| Error::usage(format!("brightness {raw:?} is not 0-255 or N%")))
}

fn resolve_color_arg(raw: &str) -> Result<Rgb> {
    if let Ok(color) = Rgb::parse(raw) {
        return Ok(color);
    }
    let lower = raw.to_ascii_lowercase();
    PRESETS
        .iter()
        .find(|(name, _)| *name == lower)
        .map(|(_, color)| *color)
        .ok_or_else(|| {
            Error::usage(format!(
                "unknown colour or preset {raw:?}; run `acer-kbd presets`"
            ))
        })
}

fn variant_label(variant: Variant, resolved: Variant) -> String {
    match variant {
        Variant::Auto => format!("auto ({})", label(resolved)),
        other => label(other).to_string(),
    }
}

fn label(variant: Variant) -> &'static str {
    match variant {
        Variant::Auto => "auto",
        Variant::Dark => "dark",
        Variant::Light => "light",
    }
}

fn print_status(status: &acer_kbd::app::Status) {
    let percent = u32::from(status.brightness) * 100 / u32::from(status.max_brightness.max(1));
    println!("device      {}", status.device);
    println!(
        "brightness  {} / {} ({}%)",
        status.brightness, status.max_brightness, percent
    );
    println!("colour      {}", status.color);
    println!("configured  {}", status.configured);
    println!("mode        {}", status.mode.as_str());
    if status.mode == Mode::Theme {
        println!(
            "theme       ansi {} -> {} [{}]",
            status.theme_index,
            status
                .theme_resolved
                .map(|c| c.to_string())
                .unwrap_or_else(|| "unavailable".into()),
            variant_label(status.theme_variant, status.theme_variant_resolved)
        );
    }
    println!("config      {}", status.config_path);
    println!("state       {}", status.state_path);
    if let Some(warning) = &status.theme_warning {
        println!("warning     {warning}");
    }
}

fn status_json(status: &acer_kbd::app::Status) -> String {
    let value = serde_json::json!({
        "device": status.device,
        "brightness": status.brightness,
        "max_brightness": status.max_brightness,
        "color": status.color.to_hex(),
        "configured": status.configured.to_hex(),
        "mode": status.mode.as_str(),
        "theme_index": status.theme_index,
        "theme_variant": match status.theme_variant {
            Variant::Auto => "auto",
            Variant::Dark => "dark",
            Variant::Light => "light",
        },
        "theme_variant_resolved": match status.theme_variant_resolved {
            Variant::Auto => "auto",
            Variant::Dark => "dark",
            Variant::Light => "light",
        },
        "theme_color": status.theme_resolved.map(|c| c.to_hex()),
        "theme_warning": status.theme_warning,
        "config_path": status.config_path,
        "state_path": status.state_path,
        "picker": which("wofi").map(|_| "wofi")
            .or_else(|| which("fuzzel").map(|_| "fuzzel"))
            .or_else(|| which("zenity").map(|_| "zenity")),
    });
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
}
