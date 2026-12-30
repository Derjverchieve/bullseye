//! Anki gate: while any session is locked, the service holds the gate's files open and shares
//! them for reading only, so nobody can edit, delete or rename them.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use crate::session::Sessions;
use crate::sync::spawn_critical;

const FILE_SHARE_READ: u32 = 1;

const GUARDED: [&str; 3] =
    [r"C:\AnkiGate\anki_gate.py", r"C:\AnkiGate\gate_extension\manifest.json", r"C:\AnkiGate\gate_extension\background.js"];

#[derive(Default)]
struct Held(Vec<(PathBuf, File)>);

impl Held {
    fn update<P: AsRef<Path>>(&mut self, locked: bool, paths: &[P]) {
        if !locked {
            self.0.clear();
            return;
        }
        for path in paths.iter().map(AsRef::as_ref) {
            if self.0.iter().any(|(held, _)| held == path) {
                continue;
            }
            // A file that is missing, or open for writing right now, is tried again next time.
            if let Ok(file) = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path) {
                self.0.push((path.to_path_buf(), file));
            }
        }
    }
}

pub fn spawn(sessions: Sessions) {
    spawn_critical("guard", move || {
        let mut held = Held::default();
        loop {
            held.update(sessions.locked().is_some(), &GUARDED);
            thread::sleep(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_held_file_can_be_read_but_not_changed() {
        let dir = std::env::temp_dir().join(format!("guard-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gate.py");
        fs::write(&file, "old").unwrap();

        let mut held = Held::default();
        held.update(true, &[&file]);
        assert_eq!(fs::read_to_string(&file).unwrap(), "old");
        assert!(fs::write(&file, "new").is_err());
        assert!(fs::remove_file(&file).is_err());
        assert!(fs::rename(&file, dir.join("other.py")).is_err());

        held.update(false, &[&file]);
        fs::write(&file, "new").unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
