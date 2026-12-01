use std::fmt;
use std::io;

/// Every failure mode that maps to a documented exit code.
///
/// Exit codes are part of the CLI contract:
///   1  unexpected I/O failure
///   2  bad usage or bad configuration
///   3  device or kernel module missing
///   4  permission denied on the sysfs attributes
///   5  the firmware rejected a write
///   6  configuration or state could not be persisted
#[derive(Debug)]
pub enum Error {
    Usage(String),
    Config(String),
    Device(String),
    Permission(String),
    Firmware(String),
    Persist(String),
    Io(io::Error),
}

impl Error {
    pub fn exit_code(&self) -> u8 {
        match self {
            Error::Usage(_) | Error::Config(_) => 2,
            Error::Device(_) => 3,
            Error::Permission(_) => 4,
            Error::Firmware(_) => 5,
            Error::Persist(_) => 6,
            Error::Io(_) => 1,
        }
    }

    pub fn usage(msg: impl Into<String>) -> Self {
        Error::Usage(msg.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Usage(m) => write!(f, "{m}"),
            Error::Config(m) => write!(f, "config: {m}"),
            Error::Device(m) => write!(f, "device: {m}"),
            Error::Permission(m) => write!(f, "permission denied: {m}"),
            Error::Firmware(m) => write!(f, "firmware write failed: {m}"),
            Error::Persist(m) => write!(f, "could not persist: {m}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
