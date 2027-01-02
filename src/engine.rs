//! The Python process that does the analysis and draws the plots.
//!
//! Cytoplex and Cellestial are Python packages, so one `cellview_engine.py` runs
//! beside the window and is spoken to in lines of JSON. It is started by the first
//! request, which also installs the packages the first time, into a folder of the
//! app's own.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{anyhow, bail, Context as _, Result};
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::settings;

/// The one that runs is the first.
const SCRIPTS: [(&str, &str); 7] = [
    (
        "cellview_engine.py",
        include_str!("../engine/cellview_engine.py"),
    ),
    (
        "cellview_combine.py",
        include_str!("../engine/cellview_combine.py"),
    ),
    (
        "cellview_methods.py",
        include_str!("../engine/cellview_methods.py"),
    ),
    (
        "cellview_notebook.py",
        include_str!("../engine/cellview_notebook.py"),
    ),
    (
        "cellview_options.py",
        include_str!("../engine/cellview_options.py"),
    ),
    (
        "cellview_public.py",
        include_str!("../engine/cellview_public.py"),
    ),
    (
        "cellview_samples.py",
        include_str!("../engine/cellview_samples.py"),
    ),
];
const REQUIREMENTS: &str = include_str!("../engine/requirements.txt");
const PYTHON: &str = "3.12";

const UV_HINT: &str = if cfg!(target_os = "macos") {
    "Install it with `brew install uv` or `curl -LsSf https://astral.sh/uv/install.sh | sh`"
} else if cfg!(windows) {
    "Install it with `winget install astral-sh.uv`"
} else {
    "Install it with `curl -LsSf https://astral.sh/uv/install.sh | sh`"
};

/// What comes back from a request: any number of the first, then one of the others.
#[derive(Debug)]
pub enum Answer {
    Progress {
        text: String,
        fraction: Option<f32>,
        /// The Python an analysis runs, said once at its start.
        code: Option<String>,
    },
    Done(Value),
    Failed {
        error: String,
        /// Stopped because it was asked to.
        stopped: bool,
        /// The engine itself ended, and what it had open went with it.
        gone: bool,
    },
}

type Waiting = HashMap<u64, UnboundedSender<Answer>>;

#[derive(Default)]
struct State {
    next: u64,
    waiting: Waiting,
    /// The way in, once the engine has said hello.
    pipe: Option<ChildStdin>,
    /// Lines to send as soon as there is one.
    held: Vec<String>,
    starting: bool,
    /// Counts the processes, so that the end of an old one is told from the end of
    /// the one in use.
    run: u64,
}

pub struct Engine {
    state: Mutex<State>,
}

/// The one engine of the app, which every tab uses.
pub fn shared() -> &'static Arc<Engine> {
    static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();
    ENGINE.get_or_init(|| {
        Arc::new(Engine {
            state: Mutex::default(),
        })
    })
}

/// A dataset's number, which no other has.
pub fn new_dataset() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Engine {
    /// Sends a request about a dataset. The answers come on the channel; the number is
    /// for cancelling it.
    pub fn ask(
        self: &Arc<Self>,
        data: u64,
        op: &str,
        mut with: Value,
    ) -> (u64, UnboundedReceiver<Answer>) {
        let (tx, rx) = unbounded();
        let mut state = self.state.lock().unwrap();
        // The engine's hello has number 0.
        state.next += 1;
        let id = state.next;
        with["id"] = json!(id);
        with["op"] = json!(op);
        with["data"] = json!(data.to_string());
        state.waiting.insert(id, tx);
        self.send(&mut state, with.to_string());
        if state.pipe.is_none() && !state.starting {
            state.starting = true;
            state.run += 1;
            let (engine, run) = (self.clone(), state.run);
            std::thread::spawn(move || {
                if let Err(e) = engine.start(run) {
                    engine.end(run, format!("{e:#}"));
                }
            });
        }
        (id, rx)
    }

    /// Asks a request to stop. It answers for itself when it has.
    pub fn cancel(&self, data: u64, id: u64) {
        let mut state = self.state.lock().unwrap();
        if state.pipe.is_none() {
            // Not handed over yet, while the engine is being set up: it never will be.
            let ours = |line: &String| {
                serde_json::from_str::<Value>(line).is_ok_and(|v| v["id"] == json!(id))
            };
            state.held.retain(|line| !ours(line));
            if let Some(tx) = state.waiting.remove(&id) {
                let _ = tx.unbounded_send(Answer::Failed {
                    error: "Stopped".into(),
                    stopped: true,
                    gone: false,
                });
            }
            return;
        }
        drop(state);
        self.tell(json!({"id": 0, "op": "cancel", "data": data.to_string(), "target": id}));
    }

    /// Lets a dataset go.
    pub fn close(&self, data: u64) {
        self.tell(json!({"id": 0, "op": "close", "data": data.to_string()}));
    }

    /// Something with no answer, which is not worth starting an engine for.
    fn tell(&self, message: Value) {
        let mut state = self.state.lock().unwrap();
        if state.pipe.is_some() || state.starting {
            self.send(&mut state, message.to_string());
        }
    }

    fn send(&self, state: &mut State, line: String) {
        match &mut state.pipe {
            // If it cannot be written, the engine has ended, and the thread that
            // reads from it says so to everyone waiting.
            Some(pipe) => {
                let _ = writeln!(pipe, "{line}").and_then(|_| pipe.flush());
            }
            None => state.held.push(line),
        }
    }

    fn progress(&self, text: &str) {
        for tx in self.state.lock().unwrap().waiting.values() {
            let _ = tx.unbounded_send(Answer::Progress {
                text: text.to_string(),
                fraction: None,
                code: None,
            });
        }
    }

    /// Everyone waiting is told it is over, and the next request starts afresh.
    fn end(&self, run: u64, error: String) {
        let mut state = self.state.lock().unwrap();
        if state.run != run {
            return;
        }
        state.pipe = None;
        state.starting = false;
        state.held.clear();
        for (_, tx) in state.waiting.drain() {
            let _ = tx.unbounded_send(Answer::Failed {
                error: error.clone(),
                stopped: false,
                gone: true,
            });
        }
    }

    /// Installs what is needed, starts the process and reads from it until it ends.
    fn start(self: &Arc<Self>, run: u64) -> Result<()> {
        let home = settings::home();
        let python = python(&home, &|line| self.progress(line))?;
        self.progress("Starting the engine");
        let folder = home.join("engine").join(format!(
            "engine-{}",
            &digest(&SCRIPTS.map(|(_, text)| text.as_bytes()))[..12]
        ));
        for (name, text) in SCRIPTS {
            let path = folder.join(name);
            if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
                settings::write_whole(&path, text.as_bytes()).context("writing the engine")?;
            }
        }
        let script = folder.join(SCRIPTS[0].0);
        let mut child = quiet(&python)
            // Nothing from the user's own Python: not its packages, not its settings.
            .args(["-I", "-X", "utf8"])
            .arg(&script)
            .arg(home.join("cache"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("starting {}", python.display()))?;
        let stdin = child.stdin.take().expect("piped");
        let stdout = child.stdout.take().expect("piped");
        let said = last_words(&mut child);

        let mut stdin = Some(stdin);
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let id = message["id"].as_u64().unwrap_or(0);
            let mut state = self.state.lock().unwrap();
            if state.run != run {
                break;
            }
            if id == 0 {
                // It is up: hand over what was asked in the meantime.
                state.pipe = stdin.take();
                state.starting = false;
                for line in std::mem::take(&mut state.held) {
                    self.send(&mut state, line);
                }
                continue;
            }
            hand_over(&mut state.waiting, id, message);
        }
        let status = child.wait()?;
        let said = said.lock().unwrap().join("\n");
        let last = said.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
        bail!("The engine stopped ({status}). {last}")
    }
}

fn hand_over(waiting: &mut Waiting, id: u64, mut message: Value) {
    let answer = if let Some(ok) = message.get_mut("ok") {
        Answer::Done(ok.take())
    } else if let Some(error) = message["error"].as_str() {
        Answer::Failed {
            error: error.to_string(),
            stopped: message["stopped"].as_bool().unwrap_or(false),
            gone: false,
        }
    } else {
        if let Some(tx) = waiting.get(&id) {
            let _ = tx.unbounded_send(Answer::Progress {
                text: message["text"].as_str().unwrap_or("").to_string(),
                fraction: message["progress"].as_f64().map(|f| f as f32),
                code: message["code"].as_str().map(String::from),
            });
        }
        return;
    };
    if let Some(tx) = waiting.remove(&id) {
        let _ = tx.unbounded_send(answer);
    }
}

/// Keeps the last lines a process writes to stderr, and passes them on.
fn last_words(child: &mut Child) -> Arc<Mutex<Vec<String>>> {
    let kept: Arc<Mutex<Vec<String>>> = Arc::default();
    if let Some(stderr) = child.stderr.take() {
        let kept = kept.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                eprintln!("engine: {line}");
                let mut kept = kept.lock().unwrap();
                kept.push(line);
                if kept.len() > 40 {
                    kept.remove(0);
                }
            }
        });
    }
    kept
}

fn digest(parts: &[&[u8]]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
        hash.update([0]);
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// A command that opens no console window of its own on Windows.
fn quiet(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn find_uv() -> Option<PathBuf> {
    // The app that is downloaded has its own, beside the program.
    if let Some(own) = own_uv(&std::env::current_exe().unwrap_or_default()) {
        return Some(own);
    }
    if let Ok(p) = which::which("uv") {
        return Some(p);
    }
    // An app started from the desktop does not get a login shell's PATH, so the usual
    // places are looked in too.
    let home = dirs::home_dir().unwrap_or_default();
    let mut places = vec![home.join(".local/bin"), home.join(".cargo/bin")];
    if cfg!(windows) {
        if let Some(local) = dirs::data_local_dir() {
            places.push(local.join("Programs").join("uv"));
            places.push(local.join("Microsoft").join("WinGet").join("Links"));
        }
    } else {
        places.push("/opt/homebrew/bin".into());
        places.push("/usr/local/bin".into());
    }
    let name = format!("uv{}", std::env::consts::EXE_SUFFIX);
    places
        .into_iter()
        .map(|d| d.join(&name))
        .find(|p| p.is_file())
}

/// The `uv` in the same app. A build that is in no app has none.
fn own_uv(program: &Path) -> Option<PathBuf> {
    let program = program.canonicalize().ok()?;
    let own = program.parent()?.join("uv");
    (own.is_file() && own.parent()?.ends_with("Contents/MacOS")).then_some(own)
}

fn python_in(venv: &Path) -> PathBuf {
    if cfg!(windows) {
        venv.join("Scripts").join("python.exe")
    } else {
        venv.join("bin").join("python")
    }
}

/// The Python with the packages in it, installed if it is not there yet.
fn python(home: &Path, say: &dyn Fn(&str)) -> Result<PathBuf> {
    // For working on the engine, and for tests: a Python that has them already.
    if let Some(python) = std::env::var_os("CELLVIEW_PYTHON") {
        return Ok(python.into());
    }
    // A version of the app with other packages gets an environment of its own.
    let name = &digest(&[PYTHON.as_bytes(), REQUIREMENTS.as_bytes()])[..12];
    let folder = home.join("engine");
    let venv = folder.join(format!("python-{name}"));
    if python_in(&venv).is_file() {
        return Ok(python_in(&venv));
    }
    let uv = find_uv().ok_or_else(|| {
        anyhow!("cellview needs `uv` to set up Cytoplex and Cellestial. {UV_HINT}, then try again.")
    })?;
    std::fs::create_dir_all(&folder)?;
    // Built beside its place and moved there when it is whole, so an install that was
    // cut short is not taken for a finished one.
    let part = folder.join(format!(".python-{name}.{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&part);
    let list = folder.join(format!("requirements-{name}.txt"));
    settings::write_whole(&list, REQUIREMENTS.as_bytes())?;
    say("Setting up Python. This happens once.");
    let made = run(
        quiet(&uv)
            // Not one from elsewhere on the computer, which can be for another processor, or gone
            // after an upgrade.
            .args(["venv", "--relocatable", "--managed-python"])
            .args(["--python", PYTHON])
            .arg(&part),
        say,
    )
    .and_then(|_| {
        say("Installing Cytoplex and Cellestial");
        run(
            quiet(&uv)
                .args(["pip", "install", "--python"])
                .arg(python_in(&part))
                .arg("-r")
                .arg(&list),
            say,
        )
    });
    if let Err(e) = made {
        let _ = std::fs::remove_dir_all(&part);
        return Err(e.context("Setting up the engine did not work"));
    }
    put(&part, &venv)?;
    Ok(python_in(&venv))
}

/// Moves a Python that is whole to its place.
fn put(part: &Path, venv: &Path) -> Result<()> {
    if std::fs::rename(part, venv).is_ok() {
        return Ok(());
    }
    // Another window may have been first. Or what is there is no use any more, as the Python it
    // leads to was removed.
    if !python_in(venv).is_file() {
        let _ = std::fs::remove_dir_all(venv);
        let _ = std::fs::rename(part, venv);
    }
    let _ = std::fs::remove_dir_all(part);
    if !python_in(venv).is_file() {
        bail!("The engine could not be put in {}", venv.display());
    }
    Ok(())
}

/// Runs a program to its end, passing on what it says.
fn run(command: &mut Command, say: &dyn Fn(&str)) -> Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut last = Vec::new();
    let mut stderr = BufReader::new(child.stderr.take().expect("piped"));
    let mut line = Vec::new();
    // `uv` redraws lines with carriage returns.
    for byte in stderr.by_ref().bytes().map_while(Result::ok) {
        if byte != b'\n' && byte != b'\r' {
            line.push(byte);
            continue;
        }
        let text = String::from_utf8_lossy(&line).trim().to_string();
        line.clear();
        if !text.is_empty() {
            say(&text);
            last.push(text);
        }
    }
    let status = child.wait()?;
    if !status.success() {
        let from = last.len().saturating_sub(4);
        bail!("{}", last[from..].join(" "));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Whether there is a Python with the packages to test against. CI sets it, and
    /// `CELLVIEW_NEED_ENGINE` there makes a missing one an error, not a skip.
    pub fn ready() -> bool {
        let ready = std::env::var_os("CELLVIEW_PYTHON").is_some();
        if !ready {
            assert!(
                std::env::var_os("CELLVIEW_NEED_ENGINE").is_none(),
                "CELLVIEW_PYTHON is not set"
            );
            eprintln!("skipped: set CELLVIEW_PYTHON to a Python with engine/requirements.txt");
        }
        ready
    }

    fn wait(mut rx: UnboundedReceiver<Answer>) -> Answer {
        use futures::StreamExt;
        futures::executor::block_on(async {
            loop {
                match rx.next().await.expect("an answer") {
                    Answer::Progress { .. } => {}
                    answer => return answer,
                }
            }
        })
    }

    #[cfg(unix)]
    #[test]
    fn a_python_that_is_gone_is_replaced() {
        let folder = std::env::temp_dir().join(format!("cellview-put-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (part, venv) = (folder.join("part"), folder.join("venv"));
        for place in [&part, &venv] {
            std::fs::create_dir_all(place.join("bin")).unwrap();
        }
        std::fs::write(python_in(&part), "new").unwrap();
        // What is left when the Python that uv installed is removed: a link to nothing.
        std::os::unix::fs::symlink(folder.join("gone"), python_in(&venv)).unwrap();
        put(&part, &venv).unwrap();
        assert_eq!(std::fs::read_to_string(python_in(&venv)).unwrap(), "new");

        // One that works is left alone.
        std::fs::create_dir_all(part.join("bin")).unwrap();
        std::fs::write(python_in(&part), "newer").unwrap();
        put(&part, &venv).unwrap();
        assert_eq!(std::fs::read_to_string(python_in(&venv)).unwrap(), "new");
        assert!(!part.exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn answers_find_their_way_and_a_dead_engine_is_replaced() {
        if !ready() {
            return;
        }
        // Not the shared one, which other tests are using.
        let engine = Arc::new(Engine {
            state: Mutex::default(),
        });
        let (_, rx) = engine.ask(1, "open", json!({"path": "samples/pbmc3k.h5ad"}));
        let Answer::Done(info) = wait(rx) else {
            panic!("not opened")
        };
        assert_eq!(info["cells"], 2700);
        let (_, rx) = engine.ask(1, "nonsense", json!({}));
        assert!(matches!(wait(rx), Answer::Failed { gone: false, .. }));

        // Its way in closed, the engine ends, and says so to whoever waits.
        let (tx, rx) = unbounded();
        {
            let mut state = engine.state.lock().unwrap();
            state.waiting.insert(999, tx);
            state.pipe = None;
            state.starting = true;
        }
        assert!(matches!(wait(rx), Answer::Failed { gone: true, .. }));
        let (_, rx) = engine.ask(2, "open", json!({"path": "samples/pbmc3k.h5ad"}));
        assert!(matches!(wait(rx), Answer::Done(_)));
    }

    #[test]
    fn a_request_is_stopped_before_the_engine_is_up() {
        let engine = Arc::new(Engine {
            state: Mutex::new(State {
                starting: true,
                ..State::default()
            }),
        });
        let (id, rx) = engine.ask(1, "open", json!({"path": "a"}));
        let (_, _other) = engine.ask(2, "open", json!({"path": "b"}));
        engine.cancel(1, id);
        assert!(matches!(wait(rx), Answer::Failed { stopped: true, .. }));
        let state = engine.state.lock().unwrap();
        assert_eq!((state.held.len(), state.waiting.len()), (1, 1));
    }

    #[test]
    fn the_app_uses_the_uv_inside_it() {
        let folder = std::env::temp_dir().join(format!("cellview-own-uv-{}", std::process::id()));
        let programs = folder.join("cellview.app/Contents/MacOS");
        std::fs::create_dir_all(&programs).unwrap();
        for file in [&folder, &programs] {
            std::fs::write(file.join("cellview"), "").unwrap();
        }
        let inside = programs.join("cellview");
        assert_eq!(own_uv(&inside), None);
        std::fs::write(programs.join("uv"), "").unwrap();
        std::fs::write(folder.join("uv"), "").unwrap();
        let own = programs.join("uv").canonicalize().unwrap();
        assert_eq!(own_uv(&inside), Some(own));
        // One that lies beside a build is not its own.
        assert_eq!(own_uv(&folder.join("cellview")), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_program_that_fails_says_why() {
        let mut command = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "echo no such package 1>&2 & exit 1"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "echo no such package >&2; exit 1"]);
            c
        };
        let error = run(&mut command, &|_| {}).unwrap_err().to_string();
        assert!(error.contains("no such package"), "{error}");
    }
}
