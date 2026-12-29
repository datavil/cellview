//! Preferences and what was open, kept as JSON under `~/.cellview`.
//!
//! A file that is missing or unreadable means the defaults.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Drawn dark rather than light.
    pub dark: bool,
    /// The view of the plots white, also in a dark window.
    pub white_plots: bool,
    /// The panel at the left of the view.
    pub panel: bool,
    /// The panel that adjusts the plot, at the right of the view.
    pub sidebar: bool,
    pub side_width: f32,
    /// Group names written on the cells rather than beside them.
    pub labels: bool,
    /// Short arrows in the corner instead of whole axes.
    pub arrows: bool,
    /// The colours of groups, and those of numbers.
    pub palette: String,
    pub ramp: String,
    /// What groups are compared by, among `data::TESTS`.
    pub test: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            dark: false,
            white_plots: false,
            panel: true,
            sidebar: true,
            side_width: crate::theme::SIDE_WIDTH,
            labels: false,
            // Cellestial has whole axes: see deviations.md.
            arrows: true,
            palette: "cellestial".into(),
            ramp: "cellestial".into(),
            test: crate::data::TESTS[0].0.into(),
        }
    }
}

/// The app's own folder. Tests run the real app, and must not read or change the
/// real one.
pub fn home() -> PathBuf {
    #[cfg(test)]
    return test_home::path();
    #[cfg(not(test))]
    dirs::home_dir().unwrap_or_default().join(".cellview")
}

/// The folder the tests of one run share, which can take over 500 MB.
#[cfg(test)]
mod test_home {
    use std::path::{Path, PathBuf};
    use std::sync::Once;
    use std::time::Duration;

    const NAME: &str = "cellview-test-";

    extern "C" {
        /// Of the C library: the test runner has nothing that runs after the last test.
        fn atexit(call: extern "C" fn()) -> std::ffi::c_int;
    }

    pub fn path() -> PathBuf {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            // A run that was killed could not remove its own.
            sweep(&std::env::temp_dir(), Duration::from_secs(24 * 60 * 60));
            // SAFETY: `remove` is a plain function that lives as long as the program.
            unsafe { atexit(remove) };
        });
        own()
    }

    fn own() -> PathBuf {
        std::env::temp_dir().join(format!("{NAME}{}", std::process::id()))
    }

    extern "C" fn remove() {
        // The engine may still be writing its last file, so try more than once.
        for _ in 0..20 {
            let _ = std::fs::remove_dir_all(own());
            if !own().exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Removes the folders of runs that were last changed longer ago than `age`.
    fn sweep(dir: &Path, age: Duration) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let ours = entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix(NAME))
                .is_some_and(|id| id.parse::<u32>().is_ok());
            let old = || {
                let changed = entry.metadata().and_then(|m| m.modified()).ok();
                changed.is_some_and(|t| t.elapsed().is_ok_and(|e| e > age))
            };
            if ours && old() {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    #[test]
    fn only_old_folders_of_tests_are_swept() {
        let dir = super::home().join("sweep");
        for name in ["cellview-test-1", "cellview-test-notes", "other"] {
            std::fs::create_dir_all(dir.join(name).join("cache")).unwrap();
        }
        sweep(&dir, Duration::from_secs(60));
        assert!(dir.join("cellview-test-1").exists());
        std::thread::sleep(Duration::from_millis(20));
        sweep(&dir, Duration::ZERO);
        assert!(!dir.join("cellview-test-1").exists());
        assert!(dir.join("cellview-test-notes").exists());
        assert!(dir.join("other").exists());
    }
}

pub fn read<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    if cfg!(test) {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(home().join(name)).ok()?).ok()
}

/// Writes quietly: losing a preference is not worth interrupting anyone over.
pub fn write<T: Serialize>(name: &str, value: &T) {
    if cfg!(test) {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(value) {
        let _ = write_whole(&home().join(name), text.as_bytes());
    }
}

/// Write a file so that it is either all there or as it was before: beside it first,
/// then moved into its place.
pub fn write_whole(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let part = path.with_file_name(format!(
        ".{name}.{}-{}.part",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let done = std::fs::write(&part, contents).and_then(|_| std::fs::rename(&part, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Where the look of the window at some data is kept: a file for each, by its place. The
/// name is an FNV-1a hash of it, which stays the same from one version to the next.
fn look_path(origin: &str) -> PathBuf {
    let hash = origin.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    home().join("looks").join(format!("{hash:016x}.json"))
}

/// The tabs and settings the window had at these data when they were last open.
pub fn read_look(origin: &str) -> Option<Value> {
    let text = std::fs::read_to_string(look_path(origin)).ok()?;
    let look: Value = serde_json::from_str(&text).ok()?;
    (look["open"] == origin).then_some(look)
}

pub fn write_look(origin: &str, look: &Value) {
    let _ = write_whole(&look_path(origin), look.to_string().as_bytes());
}

/// Drops the look of data that are gone.
pub fn forget_look(origin: &str) {
    let _ = std::fs::remove_file(look_path(origin));
}

/// How many files are remembered.
const RECENT: usize = 10;

pub fn recent() -> Vec<String> {
    read("recent.json").unwrap_or_default()
}

/// Put something opened at the head of the recent list.
pub fn remember(origin: &str) {
    let mut list = recent();
    list.retain(|o| o != origin);
    list.insert(0, origin.to_string());
    list.truncate(RECENT);
    write("recent.json", &list);
}

impl gpui::Global for Settings {}

/// Changes the preferences every tab reads, and keeps them. The window's own, which
/// `theme` holds, are written along with them.
pub fn change(cx: &mut gpui::App, with: impl FnOnce(&mut Settings)) {
    let mut settings = cx.global::<Settings>().clone();
    with(&mut settings);
    settings.dark = crate::theme::dark();
    settings.white_plots = crate::theme::white_plots();
    settings.panel = crate::theme::panel();
    settings.sidebar = crate::theme::sidebar();
    settings.side_width = crate::theme::side_width();
    settings.save();
    cx.set_global(settings);
}

impl Settings {
    pub fn load() -> Settings {
        read("settings.json").unwrap_or_default()
    }

    pub fn save(&self) {
        write("settings.json", self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_left_out_is_the_default() {
        let s: Settings = serde_json::from_str(r#"{"dark": true, "gone": 3}"#).unwrap();
        assert!(s.dark);
        assert_eq!(s.palette, "cellestial");
        assert!(s.arrows);
        let s: Settings = serde_json::from_str(r#"{"arrows": false}"#).unwrap();
        assert!(!s.arrows);
    }

    #[test]
    fn a_file_is_written_whole() {
        let path = home().join("whole").join("a.json");
        write_whole(&path, b"one").unwrap();
        write_whole(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
