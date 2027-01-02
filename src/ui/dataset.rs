//! What a window is about: one dataset, which all of its tabs show in their own ways.
//!
//! Opening, analysing and naming happen here, so whatever tab they were asked for in, every
//! tab has the result, and closing that tab does not end them.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::channel::mpsc::UnboundedReceiver;
use futures::StreamExt;
use gpui::{
    AnyWindowHandle, App, Context, Entity, EventEmitter, Global, SharedString, Task, WeakEntity,
};
use serde_json::{json, Value};

use crate::data::{Info, NotebookCell, Params, Plan, Sketch, Suggested};
use crate::engine::{self, Answer};
use crate::settings;
use crate::ui::progress::Progress;

/// The sample, by the name it is remembered by, and as it is in the program.
pub const SAMPLE: &str = "sample:pbmc3k";
const PBMC3K: &[u8] = include_bytes!("../../samples/pbmc3k.h5ad");

/// An example that is downloaded when it is first opened, and then kept.
pub struct Sample {
    /// What it is remembered by.
    pub origin: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    /// Whose data they are.
    pub source: &'static str,
    pub megabytes: u32,
    file: &'static str,
    /// Its name among those of Cellucid, and the checksum Git has for it.
    remote: (&'static str, &'static str),
}

/// One for each thing PBMC 3k does not have.
pub const SAMPLES: [Sample; 4] = [
    Sample {
        origin: "sample:pancreas",
        name: "Pancreas",
        note: "3,696 cells, velocities",
        source: "Bastidas-Ponce et al. 2019, Development",
        megabytes: 7,
        file: "pancreas.zarr",
        remote: ("pancreas.zarr", "56fc788762db81a5d5555a8063ec3abdfba0f239"),
    },
    Sample {
        origin: "sample:brain",
        name: "Brain section",
        note: "3,639 spots, tissue",
        source: "Maynard et al. 2021, Nat Neurosci",
        megabytes: 16,
        file: "brain-section.zarr",
        remote: ("maynard.zarr", "f5c445962c19cc87336e45f70fb82627997f6fb7"),
    },
    Sample {
        origin: "sample:interferon",
        name: "Interferon",
        note: "24,673 cells, 2 conditions",
        source: "Kang et al. 2018, Nat Biotechnol",
        megabytes: 19,
        file: "interferon.zarr",
        remote: ("kang.zarr", "d48bf49a0464e550490154251797ab427f899aef"),
    },
    Sample {
        origin: "sample:pbmc10k",
        name: "PBMC 10k",
        note: "11,769 cells, raw counts",
        source: "10x Genomics 2018, CC BY 4.0",
        megabytes: 37,
        file: "pbmc10k.h5",
        remote: (
            "pbmc10k_v3_filtered_feature_bc_matrix.h5",
            "981f7264a74d72b100a929f7338ee7f8f8b61d5c",
        ),
    },
];

impl Sample {
    pub fn path(&self) -> PathBuf {
        settings::home().join("samples").join(self.file)
    }
}

pub fn sample(origin: &str) -> Option<&'static Sample> {
    SAMPLES.iter().find(|s| s.origin == file_of(origin))
}

/// What stands between a file and the subset of its cells in what a window is about, so that each
/// subset is remembered with its own tabs.
const SUBSET: &str = "#subset=";
/// The same for X or .raw of it, which is before the subset, as each has its own. The file alone is
/// whichever was shown last.
const SIDE: &str = "#side=";

/// The file, which of X and .raw, and the subset of what a window is about.
fn parts_of(origin: &str) -> (&str, Option<&str>, Option<&str>) {
    let cut = |origin, at| match str::rsplit_once(origin, at) {
        Some((before, which)) => (before, Some(which)),
        None => (origin, None),
    };
    let (rest, subset) = cut(origin, SUBSET);
    let (file, side) = cut(rest, SIDE);
    (file, side, subset)
}

pub fn file_of(origin: &str) -> &str {
    parts_of(origin).0
}

/// All cells of X or .raw of a file.
pub fn at_side(origin: &str, side: &str) -> String {
    format!("{}{SIDE}{side}", file_of(origin))
}

/// A subset, or all cells, of the same file and of the same of X and .raw.
pub fn at_subset(origin: &str, which: Option<&str>) -> String {
    let all = origin.rsplit_once(SUBSET).map_or(origin, |(all, _)| all);
    which.map_or(all.into(), |which| format!("{all}{SUBSET}{which}"))
}

/// Why a request came to nothing.
pub struct Failure {
    pub error: String,
    pub stopped: bool,
    pub gone: bool,
}

/// Something that keeps every tab waiting, and how far it is.
#[derive(Clone)]
pub struct Busy {
    pub title: SharedString,
    pub progress: Progress,
    /// What was done before that.
    pub log: Vec<SharedString>,
    /// The Python being run, where it is an analysis.
    pub code: Option<String>,
    /// The engine's number for it, to stop it by.
    pub request: u64,
}

/// What there is to know of the data. Each tab keeps a copy, taken when it changes.
#[derive(Clone, Default)]
pub struct Known {
    /// The engine's number for what is open: a new one for each file, so an answer
    /// about the last file is not taken for one about this.
    pub data: u64,
    /// What was opened, as `reopen` takes it.
    pub origin: Option<String>,
    pub info: Option<Arc<Info>>,
    /// Counts the times the data changed, as the same plot is then another picture.
    pub revision: u64,
    pub busy: Option<Busy>,
    pub params: Params,
    /// The plots drawn of these data, by `drawn_key`.
    pub drawn: HashSet<String>,
    pub suggested: Option<Suggested>,
    pub passing: Option<usize>,
    /// The Python the analysis would run with the settings as they are.
    pub code: Option<String>,
    /// The same as the cells of a notebook.
    pub notebook: Arc<Vec<NotebookCell>>,
    /// How it would run, and what the data are made of.
    pub plan: Option<Arc<Plan>>,
    pub sketch: Option<Arc<Sketch>>,
    /// Genes left out of the plots that choose theirs, and of nothing else.
    pub hidden: Arc<Vec<String>>,
    /// Whether the genes were put in order for these data.
    pub ranked: bool,
}

pub struct Dataset {
    known: Known,
    task: Option<Task<()>>,
}

/// The dataset of each window, by which the one that has a file is found.
#[derive(Default)]
struct Shown(Vec<(AnyWindowHandle, WeakEntity<Dataset>)>);

impl Global for Shown {}

/// Remembers which window shows a dataset.
pub fn shown_in(window: AnyWindowHandle, set: &Entity<Dataset>, cx: &mut App) {
    let shown = &mut cx.default_global::<Shown>().0;
    shown.retain(|(other, set)| *other != window && set.upgrade().is_some());
    shown.push((window, set.downgrade()));
}

/// Brings the window that has a file to the front, and says whether there is one. `here` is
/// the dataset it is asked for, which can be opened again.
pub fn bring_forward(origin: &str, here: Option<&Entity<Dataset>>, cx: &mut App) -> bool {
    // As the system knows it, whichever way it was reached.
    let place = |origin: &str| {
        let path = path_of(origin);
        path.canonicalize().unwrap_or(path)
    };
    let wanted = place(origin);
    let shown = cx.default_global::<Shown>().0.clone();
    let window = shown.into_iter().find(|(_, set)| {
        set.upgrade().is_some_and(|set| {
            let origin = &set.read(cx).known.origin;
            here != Some(&set) && origin.as_ref().is_some_and(|o| place(o) == wanted)
        })
    });
    let Some((window, _)) = window else {
        return false;
    };
    cx.defer(move |cx| {
        let _ = window.update(cx, |_, window, _| window.activate_window());
    });
    true
}

/// Where what is remembered by some name is.
fn path_of(origin: &str) -> PathBuf {
    let origin = file_of(origin);
    if origin == SAMPLE {
        return settings::home().join("samples").join("pbmc3k.h5ad");
    }
    sample(origin).map_or_else(|| origin.into(), Sample::path)
}

/// The engine ended, and what it had open went with it.
pub struct Lost;

impl EventEmitter<Lost> for Dataset {}

/// Waits for the end of a small question, whose progress nobody watches. None when it was
/// given up.
pub async fn answer(mut answers: UnboundedReceiver<Answer>) -> Option<Result<Value, Failure>> {
    loop {
        match answers.next().await? {
            Answer::Progress { .. } => {}
            Answer::Done(value) => return Some(Ok(value)),
            Answer::Failed {
                error,
                stopped,
                gone,
            } => {
                return Some(Err(Failure {
                    error,
                    stopped,
                    gone,
                }))
            }
        }
    }
}

pub fn origin_name(origin: &str) -> String {
    let origin = file_of(origin);
    if origin == SAMPLE {
        return "PBMC 3k".into();
    }
    if let Some(sample) = sample(origin) {
        return sample.name.into();
    }
    Path::new(origin)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| origin.to_string())
}

impl Dataset {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // It is closed with the last tab that shows it.
        cx.on_release(|this, _| engine::shared().close(this.known.data))
            .detach();
        Dataset {
            known: Known {
                data: engine::new_dataset(),
                ..Default::default()
            },
            task: None,
        }
    }

    pub fn known(&self) -> &Known {
        &self.known
    }

    // -- talking to the engine -------------------------------------------------------

    fn ask(
        &mut self,
        op: &str,
        with: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<Value, Failure>) + 'static,
    ) {
        let data = self.known.data;
        let (_, answers) = engine::shared().ask(data, op, with);
        cx.spawn(async move |this, cx| {
            let Some(result) = answer(answers).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.known.data == data {
                    then(this, result);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Asks something that keeps the window waiting. `then` takes the answer in, and
    /// `after` tells who asked once every tab knows.
    fn work(
        &mut self,
        title: impl Into<SharedString>,
        op: &str,
        with: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Value, &mut Context<Self>) -> Result<(), String> + 'static,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        let data = self.known.data;
        let (request, mut answers) = engine::shared().ask(data, op, with);
        self.known.busy = Some(Busy {
            title: title.into(),
            progress: Progress::new(""),
            log: Vec::new(),
            code: None,
            request,
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            while let Some(answer) = answers.next().await {
                let result = match answer {
                    Answer::Progress {
                        text,
                        fraction,
                        code,
                    } => {
                        let _ = this.update(cx, |this, cx| {
                            let ours = |b: &&mut Busy| b.request == request;
                            if let Some(busy) = this.known.busy.as_mut().filter(ours) {
                                let before = busy.progress.text.clone();
                                if before != text && !before.is_empty() {
                                    busy.log.push(before);
                                }
                                busy.progress.take(text, fraction);
                                busy.code = code.or(busy.code.take());
                                cx.notify();
                            }
                        });
                        continue;
                    }
                    Answer::Done(value) => Ok(value),
                    Answer::Failed {
                        error,
                        stopped,
                        gone,
                    } => Err(Failure {
                        error,
                        stopped,
                        gone,
                    }),
                };
                let result = this.update(cx, |this, cx| {
                    let ours = this
                        .known
                        .busy
                        .as_ref()
                        .is_some_and(|b| b.request == request);
                    if this.known.data != data || !ours {
                        return None;
                    }
                    this.known.busy = None;
                    // Kept until the end of this, which it is running in.
                    let task = this.task.take();
                    cx.defer(move |_| drop(task));
                    let result = result.and_then(|value| {
                        then(this, value, cx).map_err(|error| Failure {
                            error,
                            stopped: false,
                            gone: false,
                        })
                    });
                    if matches!(&result, Err(f) if f.gone) {
                        this.lost(cx);
                    }
                    if this.known.info.is_none() {
                        this.known.origin = None;
                    }
                    cx.notify();
                    Some(result)
                });
                if let Ok(Some(result)) = result {
                    let _ = cx.update(|cx| after(result, cx));
                }
                return;
            }
        }));
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(busy) = &mut self.known.busy {
            engine::shared().cancel(self.known.data, busy.request);
            busy.title = "Stopping".into();
            cx.notify();
        }
    }

    /// The engine ended. The file can be opened again; the analysis is kept beside it and
    /// comes back.
    pub fn lost(&mut self, cx: &mut Context<Self>) {
        self.known = Known {
            data: engine::new_dataset(),
            revision: self.known.revision,
            ..Default::default()
        };
        cx.emit(Lost);
        cx.notify();
    }

    // -- opening ---------------------------------------------------------------------

    /// Opens a file, or the sample, in place of what is open.
    pub fn open(
        &mut self,
        origin: &str,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) -> Result<(), String> {
        let (sample, path) = (sample(origin), path_of(origin));
        if file_of(origin) == SAMPLE
            && std::fs::metadata(&path).ok().map(|m| m.len()) != Some(PBMC3K.len() as u64)
        {
            settings::write_whole(&path, PBMC3K)
                .map_err(|e| format!("The sample could not be written: {e}"))?;
        }
        if !path.exists() && sample.is_none() {
            return Err(format!("There is no {}", path.display()));
        }
        engine::shared().close(self.known.data);
        self.known = Known {
            data: engine::new_dataset(),
            origin: Some(origin.to_string()),
            revision: self.known.revision,
            ..Default::default()
        };
        let title = format!("Opening {}", origin_name(origin));
        let mut with = json!({ "path": path.to_string_lossy() });
        let (file, side, subset) = parts_of(origin);
        if let Some(which) = subset {
            with["subset"] = json!(which);
        }
        // A subset without a side is one of X.
        if let Some(side) = side.or(subset.map(|_| "X")) {
            with["side"] = json!(side);
        }
        if let Some(sample) = sample {
            let (name, sha) = sample.remote;
            with["sample"] = json!({ "name": name, "sha": sha });
        }
        let file = file.to_string();
        let then = move |this: &mut Self, value, cx: &mut Context<Self>| {
            settings::remember(&file);
            this.take(value)?;
            // By what is shown, as what was asked for can be gone. X goes by the file alone.
            if let Some(info) = &this.known.info {
                let raw = info.sides.iter().any(|s| s.shown && s.key != "X");
                let all = if raw { at_side(&file, "raw") } else { file };
                this.known.origin = Some(at_subset(&all, info.subset.as_deref()));
            }
            if this.known.info.as_ref().is_some_and(|i| i.has_counts) {
                this.ask("suggest", json!({}), cx, |this, value| {
                    this.known.suggested = value.ok().and_then(|v| serde_json::from_value(v).ok());
                });
            }
            this.look_ahead(cx);
            Ok(())
        };
        self.work(title, "open", with, cx, then, after);
        Ok(())
    }

    /// Takes the engine's description of the data.
    fn take(&mut self, value: Value) -> Result<(), String> {
        let info: Info = serde_json::from_value(value)
            .map_err(|e| format!("The engine said something unexpected: {e}"))?;
        self.known.revision += 1;
        self.known.ranked = false;
        self.known.params = info.params.clone();
        self.known.drawn = info.drawn.iter().cloned().collect();
        self.known.info = Some(Arc::new(info));
        Ok(())
    }

    // -- analysis --------------------------------------------------------------------

    /// Whether there are data, and nothing is being done to them.
    fn idle(&self) -> bool {
        self.known.info.is_some() && self.known.busy.is_none()
    }

    pub fn analyse(
        &mut self,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        if !self.idle() {
            return;
        }
        let with = json!({ "params": self.known.params });
        let then = |this: &mut Self, value, cx: &mut Context<Self>| {
            this.take(value)?;
            this.look_ahead(cx);
            Ok(())
        };
        self.work("Analysing the cells", "analyse", with, cx, then, after);
    }

    /// Finds the clusters again at the resolution set, without the rest.
    pub fn cluster(
        &mut self,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        if !self.idle() {
            return;
        }
        let kept = self.known.params.clone();
        let with = json!({ "resolution": kept.resolution });
        let then = move |this: &mut Self, value, cx: &mut Context<Self>| {
            this.take(value)?;
            // The other settings are as they were being changed.
            this.known.params = Params {
                resolution: this.known.params.resolution,
                ..kept
            };
            this.look_ahead(cx);
            Ok(())
        };
        self.work("Finding clusters", "cluster", with, cx, then, after);
    }

    /// Adds a t-SNE to the analysis there is.
    pub fn add_tsne(
        &mut self,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        if !self.idle() {
            return;
        }
        // Settings being changed are no part of it.
        let kept = self.known.params.clone();
        let then = |this: &mut Self, value, cx: &mut Context<Self>| {
            this.take(value)?;
            this.known.params = kept;
            this.look_ahead(cx);
            Ok(())
        };
        self.work(
            "Computing the t-SNE",
            "add_tsne",
            json!({}),
            cx,
            then,
            after,
        );
    }

    /// Goes back to the file as it was opened. What was made of it is put away.
    pub fn forget(
        &mut self,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        self.change_places("Undoing the analysis", "forget", cx, after);
    }

    /// Shows the analysis again that was there before that.
    pub fn bring_back(
        &mut self,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        self.change_places("Redoing the analysis", "bring_back", cx, after);
    }

    /// Shows the run before this one, which takes its place as the one before.
    pub fn use_before(
        &mut self,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        self.change_places("Restoring the previous run", "use_before", cx, after);
    }

    /// Forgets the run before, for the room it takes.
    pub fn drop_before(
        &mut self,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        if !self.idle() {
            return;
        }
        // Settings being changed are no part of it.
        let kept = self.known.params.clone();
        let then = |this: &mut Self, value, cx: &mut Context<Self>| {
            this.take(value)?;
            this.known.params = kept;
            this.look_ahead(cx);
            Ok(())
        };
        self.work(
            "Deleting the previous run",
            "drop_before",
            json!({}),
            cx,
            then,
            after,
        );
    }

    fn change_places(
        &mut self,
        title: &'static str,
        op: &str,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        if !self.idle() {
            return;
        }
        let then = |this: &mut Self, value, cx: &mut Context<Self>| {
            this.take(value)?;
            this.look_ahead(cx);
            Ok(())
        };
        self.work(title, op, json!({}), cx, then, after);
    }

    pub fn save(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
        after: impl FnOnce(Result<(), Failure>, &mut App) + 'static,
    ) {
        if !self.idle() {
            return;
        }
        let with = json!({ "path": path.to_string_lossy() });
        let then = |_: &mut Self, _, _: &mut Context<Self>| Ok(());
        self.work("Saving the data", "save_data", with, cx, then, after);
    }

    /// What the engine says after a column of names was written.
    pub fn named(&mut self, value: Value, cx: &mut Context<Self>) -> Result<(), String> {
        let params = self.known.params.clone();
        self.take(value)?;
        self.known.params = params;
        cx.notify();
        Ok(())
    }

    pub fn set_params(&mut self, params: Params, cx: &mut Context<Self>) {
        if self.known.params != params {
            self.known.params = params;
            self.look_ahead(cx);
        }
        cx.notify();
    }

    /// Hides genes from the plots that choose theirs, or brings them back.
    pub fn hide(&mut self, genes: &[String], hide: bool, cx: &mut Context<Self>) {
        let mut hidden = self.known.hidden.to_vec();
        hidden.retain(|gene| !genes.contains(gene));
        if hide {
            hidden.extend_from_slice(genes);
        }
        self.known.hidden = Arc::new(hidden);
        cx.notify();
    }

    /// Asks what the settings would do: how many cells pass, and the code to be run.
    fn look_ahead(&mut self, cx: &mut Context<Self>) {
        let params = self.known.params.clone();
        let with = json!({ "params": params });
        self.ask("passing", with, cx, move |this, value| {
            // Only the answer about the settings as they are now.
            if this.known.params == params {
                let mut value = value.unwrap_or_default();
                this.known.plan = serde_json::from_value(value["plan"].take()).ok();
                this.known.sketch = serde_json::from_value(value["sketch"].take()).ok();
                this.known.passing = value["cells"].as_u64().map(|n| n as usize);
                this.known.code = value["code"].as_str().map(String::from);
                this.known.notebook =
                    serde_json::from_value(value["notebook"].take()).unwrap_or_default();
            }
        });
    }

    /// Remembers that a plot was drawn.
    pub fn drew(&mut self, key: String, cx: &mut Context<Self>) {
        if self.known.drawn.insert(key) {
            cx.notify();
        }
    }

    /// Has the genes put in order, those first that vary most among the cells. Asked for once
    /// a plot is there, which it would keep waiting.
    pub fn rank_genes(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.known.ranked, true) {
            return;
        }
        let revision = self.known.revision;
        self.ask("rank_genes", json!({}), cx, move |this, value| {
            let Ok(mut value) = value else { return };
            let genes: Option<Vec<String>> = serde_json::from_value(value["genes"].take()).ok();
            let now = this.known.revision == revision;
            if let (Some(info), Some(genes), true) = (&mut this.known.info, genes, now) {
                let info = Arc::make_mut(info);
                info.genes = genes;
                info.variable = value["variable"].as_u64().unwrap_or(0) as usize;
            }
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_and_a_subset_are_told_from_the_file() {
        let raw = at_side("/a/b.h5ad", "raw");
        let some = at_subset(&raw, Some("7"));
        assert_eq!(parts_of(&some), ("/a/b.h5ad", Some("raw"), Some("7")));
        assert_eq!(at_subset(&some, None), raw);
        assert_eq!(at_side(&some, "X"), "/a/b.h5ad#side=X");
        // As they were before there were sides.
        let old = "/a/b.h5ad#subset=7";
        assert_eq!(parts_of(old), ("/a/b.h5ad", None, Some("7")));
        assert_eq!(origin_name(&some), "b.h5ad");
    }
}
