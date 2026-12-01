//! Interactive pickers. Wayland-native where possible, plain lists elsewhere.
//!
//! Everything here shells out to a dialog tool rather than linking a GUI
//! toolkit: the CLI stays a single small binary, and the picker inherits the
//! desktop's own theme and input handling.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::color::Rgb;
use crate::error::{Error, Result};

/// One row offered by the palette picker.
pub struct Entry {
    pub index: u8,
    pub name: &'static str,
    pub color: Rgb,
}

impl Entry {
    pub fn plain(&self) -> String {
        format!(
            "{:02}  {:<15} {}",
            self.index,
            self.name,
            self.color.to_hex()
        )
    }

    fn markup(&self) -> String {
        format!(
            "<span foreground='{}'>████</span>  {}",
            self.color.to_hex(),
            self.plain()
        )
    }
}

/// Returns the chosen ANSI slot, or `None` when the user cancels.
pub fn choose_entry(entries: &[Entry]) -> Result<Option<u8>> {
    if entries.is_empty() {
        return Err(Error::Config("the current theme exposes no colours".into()));
    }

    let plain: Vec<String> = entries.iter().map(Entry::plain).collect();
    let markup: Vec<String> = entries.iter().map(Entry::markup).collect();

    let answer = if crate::app::which("wofi").is_some() {
        run(
            Command::new("wofi")
                .args(["--dmenu", "--allow-markup", "--cache-file=/dev/null"])
                .args([
                    "--prompt",
                    "keyboard colour",
                    "--lines",
                    "16",
                    "--width",
                    "420",
                ]),
            &markup.join("\n"),
        )?
    } else if crate::app::which("fuzzel").is_some() {
        run(
            Command::new("fuzzel").args(["--dmenu", "--prompt=keyboard colour: ", "--lines=16"]),
            &plain.join("\n"),
        )?
    } else if crate::app::which("zenity").is_some() {
        choose_with_zenity(entries)?
    } else {
        return Err(Error::usage(
            "no picker found (install wofi, fuzzel or zenity), or use: acer-kbd set '#RRGGBB'",
        ));
    };

    let Some(answer) = answer else {
        return Ok(None);
    };

    // wofi echoes the row it displayed; some builds strip the markup first.
    if let Some(entry) = entries.iter().find(|e| e.plain() == answer) {
        return Ok(Some(entry.index));
    }
    if let Some(entry) = entries.iter().find(|e| answer.contains(&e.color.to_hex())) {
        return Ok(Some(entry.index));
    }
    if let Ok(color) = Rgb::parse(last_field(&answer)) {
        if let Some(entry) = entries.iter().find(|e| e.color == color) {
            return Ok(Some(entry.index));
        }
    }
    Err(Error::usage(format!(
        "could not read the picker answer {answer:?}"
    )))
}

fn choose_with_zenity(entries: &[Entry]) -> Result<Option<String>> {
    let mut cmd = Command::new("zenity");
    cmd.args([
        "--list",
        "--title=Keyboard colour",
        "--column=Slot",
        "--column=Name",
        "--column=Colour",
        "--width=340",
        "--height=420",
    ]);
    for entry in entries {
        cmd.arg(format!(
            "{:02}|{}|{}",
            entry.index,
            entry.name,
            entry.color.to_hex()
        ));
    }
    run(&mut cmd, "")
}

/// Returns the chosen colour, or `None` when the user cancels.
pub fn choose_color() -> Result<Option<Rgb>> {
    let answer = if crate::app::which("zenity").is_some() {
        run(
            Command::new("zenity").args([
                "--color-selection",
                "--show-palette",
                "--title=Keyboard colour",
            ]),
            "",
        )?
    } else if crate::app::which("kdialog").is_some() {
        run(Command::new("kdialog").args(["--getcolor", "#ffffff"]), "")?
    } else {
        return Err(Error::usage(
            "no colour dialog found (install zenity or kdialog), or use: acer-kbd set '#RRGGBB'",
        ));
    };

    match answer {
        None => Ok(None),
        Some(text) => Ok(Some(Rgb::parse(&text)?)),
    }
}

/// Spawn a dialog, feed it `input` on stdin, return the selected line.
///
/// A non-zero exit is treated as cancellation: every one of these tools uses
/// it for Escape and for closing the window.
fn run(cmd: &mut Command, input: &str) -> Result<Option<String>> {
    let mut child = cmd
        .stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::usage(format!("cannot start the picker: {e}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input.as_bytes())
            .map_err(|e| Error::usage(format!("cannot write to the picker: {e}")))?;
    }

    let out = child
        .wait_with_output()
        .map_err(|e| Error::usage(format!("picker failed: {e}")))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.is_empty() {
            return Ok(None);
        }
        return Err(Error::usage(format!("picker failed: {err}")));
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(if text.is_empty() { None } else { Some(text) })
}

fn last_field(line: &str) -> &str {
    line.split_whitespace().next_back().unwrap_or(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(index: u8, name: &'static str, hex: u32) -> Entry {
        Entry {
            index,
            name,
            color: Rgb::new(
                ((hex >> 16) & 0xFF) as u8,
                ((hex >> 8) & 0xFF) as u8,
                (hex & 0xFF) as u8,
            ),
        }
    }

    #[test]
    fn plain_row_keeps_index_name_and_hex() {
        let row = entry(4, "blue", 0x0000FF).plain();
        assert!(row.starts_with("04"));
        assert!(row.contains("blue"));
        assert!(row.ends_with("#0000FF"));
    }

    #[test]
    fn last_field_extracts_the_hex_token() {
        assert_eq!(last_field("04  blue  #0000FF"), "#0000FF");
    }
}
