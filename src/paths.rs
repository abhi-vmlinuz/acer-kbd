use std::env;
use std::path::PathBuf;

use crate::error::Result;

/// Every filesystem location the tool touches, resolved once.
///
/// `ACER_KBD_ROOT` redirects the whole tree for tests:
///   $ACER_KBD_ROOT/leds        instead of /sys/class/leds
///   $ACER_KBD_ROOT/config      instead of ~/.config/acer-kbd
///   $ACER_KBD_ROOT/var/state.toml instead of /var/lib/acer-kbd/state.toml
#[derive(Debug, Clone)]
pub struct Paths {
    pub leds_dir: PathBuf,
    pub config_dir: PathBuf,
    pub state_path: PathBuf,
    pub theme_path: PathBuf,
}

impl Paths {
    pub fn resolve() -> Result<Self> {
        if let Some(root) = env::var_os("ACER_KBD_ROOT") {
            let root = PathBuf::from(root);
            return Ok(Self {
                leds_dir: root.join("leds"),
                config_dir: root.join("config"),
                state_path: root.join("var").join("state.toml"),
                theme_path: root.join("cache").join("dms").join("dms-colors.json"),
            });
        }

        Ok(Self {
            leds_dir: PathBuf::from("/sys/class/leds"),
            config_dir: config_home().join("acer-kbd"),
            state_path: PathBuf::from("/var/lib/acer-kbd/state.toml"),
            theme_path: cache_home().join("dms").join("dms-colors.json"),
        })
    }
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }
}

fn config_home() -> PathBuf {
    // When invoked through sudo, $HOME and XDG_CONFIG_HOME describe root's
    // environment, not the person who ran the command. Prefer their home so
    // `sudo acer-kbd status` reads the same config as the unprivileged run.
    if sudo_user_home().is_none()
        && let Some(dir) = env::var_os("XDG_CONFIG_HOME")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    user_home().join(".config")
}

fn cache_home() -> PathBuf {
    if sudo_user_home().is_none()
        && let Some(dir) = env::var_os("XDG_CACHE_HOME")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    user_home().join(".cache")
}

fn user_home() -> PathBuf {
    if let Some(home) = sudo_user_home() {
        return home;
    }
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// sudo exports SUDO_UID inside the child but may rewrite HOME to the target
/// user's home. Resolve the invoker's home from /etc/passwd instead.
fn sudo_user_home() -> Option<PathBuf> {
    let uid = env::var("SUDO_UID").ok()?;
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    parse_passwd_home(&passwd, &uid)
}

fn parse_passwd_home(passwd: &str, uid: &str) -> Option<PathBuf> {
    passwd.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() >= 6 && fields[2] == uid && !fields[5].is_empty() {
            Some(PathBuf::from(fields[5]))
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_home_from_passwd_by_uid() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\n\
                      elish4h:x:1000:1000:,,,:/home/elish4h:/bin/zsh\n";
        assert_eq!(
            parse_passwd_home(passwd, "1000"),
            Some(PathBuf::from("/home/elish4h"))
        );
        assert_eq!(parse_passwd_home(passwd, "4242"), None);
    }

    #[test]
    fn malformed_passwd_lines_are_skipped() {
        let passwd = "broken\nx:y\nelish4h:x:1000:1000::/home/elish4h:/bin/zsh\n";
        assert_eq!(
            parse_passwd_home(passwd, "1000"),
            Some(PathBuf::from("/home/elish4h"))
        );
    }

    #[test]
    fn root_override_reshapes_every_path() {
        // SAFETY: single-threaded test process for this variable.
        unsafe { env::set_var("ACER_KBD_ROOT", "/tmp/fake-root") };
        let p = Paths::resolve().unwrap();
        unsafe { env::remove_var("ACER_KBD_ROOT") };

        assert_eq!(p.leds_dir, PathBuf::from("/tmp/fake-root/leds"));
        assert_eq!(p.config_dir, PathBuf::from("/tmp/fake-root/config"));
        assert_eq!(p.state_path, PathBuf::from("/tmp/fake-root/var/state.toml"));
        assert!(p.config_file().ends_with("config.toml"));
    }
}
