//! Structured persistent job lifecycle events (no secrets).

use crate::error::RuntimeError;
use crate::types::JobEvent;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct EventLog {
    path: PathBuf,
}

impl EventLog {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, RuntimeError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn emit(&self, event: &JobEvent) -> Result<(), RuntimeError> {
        let line = serde_json::to_string(event)?;
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(f, "{line}")?;
        f.sync_all()?;
        Ok(())
    }

    pub fn read_all(&self) -> Result<Vec<JobEvent>, RuntimeError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = std::fs::read_to_string(&self.path)?;
        let mut out = Vec::new();
        for (i, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<JobEvent>(line) {
                Ok(e) => out.push(e),
                Err(e) => {
                    return Err(RuntimeError::MalformedRecord(format!(
                        "event log {}:{}: {e}",
                        self.path.display(),
                        i + 1
                    )));
                }
            }
        }
        Ok(out)
    }
}
