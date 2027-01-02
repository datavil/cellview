//! Public data: a search in the list of CELLxGENE, and the download of a dataset in it, which is
//! then opened as any file. The engine keeps the list and the datasets, and has each there whole
//! or not at all. Here they are looked for, shown and asked for.

use super::*;
use gpui::{uniform_list, ScrollStrategy, UniformListScrollHandle};
use serde::Deserialize;

const WIDTH: f32 = 660.;
/// How high a dataset is in the list, and how many are in sight, with half of one to show that
/// there are more.
const LINE: f32 = 42.;
const IN_SIGHT: f32 = 8.5;
/// How wide the numbers are.
const CELLS: f32 = 66.;
const SIZE: f32 = 58.;
/// What fits on the lines of a dataset.
const TITLE: usize = 74;
const ABOUT: usize = 92;
/// What the species are called, where biologists say it shorter.
const SPECIES: [(&str, &str); 6] = [
    ("Homo sapiens", "human"),
    ("Mus musculus", "mouse"),
    ("Danio rerio", "zebrafish"),
    ("Macaca mulatta", "macaque"),
    ("Callithrix jacchus", "marmoset"),
    ("Rattus norvegicus", "rat"),
];

/// A dataset of the list, as the engine keeps it.
#[derive(Deserialize)]
struct Listed {
    version: String,
    title: String,
    paper: Option<String>,
    collection: String,
    tissue: Vec<String>,
    disease: Vec<String>,
    organism: Vec<String>,
    assay: Vec<String>,
    cells: usize,
    size: u64,
    /// All that is searched, in small letters.
    #[serde(skip)]
    words: String,
}

/// The sheet.
pub(super) struct Public {
    input: Entity<TextInput>,
    _typed: Subscription,
    scroll: UniformListScrollHandle,
    /// The engine's number for what is asked here, which is about no file that is open.
    data: u64,
    list: Arc<Vec<Listed>>,
    /// When the list was fetched, in days ago.
    age: Option<u64>,
    /// Those that have what was typed, and which of them is chosen, by their place in the list.
    found: Vec<usize>,
    chosen: Option<usize>,
    /// Where those are that were downloaded, how much there is of others, and what the disk takes.
    here: HashMap<String, String>,
    parts: HashMap<String, u64>,
    free: Option<u64>,
    /// How many times its size a dataset needs there until it is converted.
    room: u64,
    /// The request that fetches the list, and that which downloads, with how far they are.
    listing: Option<u64>,
    /// Whether it could not be fetched when it was last asked for.
    unlisted: bool,
    request: Option<u64>,
    progress: Progress,
    error: Option<SharedString>,
}

impl Drop for Public {
    fn drop(&mut self) {
        // Nobody would open what came. What is here of it is gone on with another time.
        for request in [self.listing, self.request].into_iter().flatten() {
            engine::shared().cancel(self.data, request);
        }
        engine::shared().close(self.data);
    }
}

impl Public {
    fn dataset(&self) -> Option<&Listed> {
        self.list.get(self.chosen?)
    }

    /// How much the disk has to take for the dataset chosen, where it does not.
    fn lacks(&self) -> Option<u64> {
        let one = self.dataset()?;
        if self.here.contains_key(&one.version) {
            return None;
        }
        let part = self.parts.get(&one.version).copied().unwrap_or(0);
        let needed = (self.room * one.size).saturating_sub(part);
        (needed > self.free?).then_some(needed)
    }

    /// Finds the datasets that have every word that was typed.
    fn search(&mut self, typed: &str) {
        let typed = typed.to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        let has = |one: &Listed| words.iter().all(|word| one.words.contains(word));
        let all = self.list.iter().enumerate();
        self.found = all.filter(|(_, one)| has(one)).map(|(i, _)| i).collect();
        if !self.chosen.is_some_and(|i| self.found.contains(&i)) {
            self.chosen = self.found.first().copied();
        }
    }

    /// What the engine says of the folder.
    fn take(&mut self, value: &mut Value) {
        self.here = serde_json::from_value(value["here"].take()).unwrap_or_default();
        self.parts = serde_json::from_value(value["parts"].take()).unwrap_or_default();
        self.free = value["free"].as_u64();
        self.room = value["room"].as_u64().unwrap_or(1);
    }
}

/// Reads the list the engine keeps, and how many days old it is.
fn read_list() -> Option<(Vec<Listed>, u64)> {
    let path = settings::home().join("cellxgene").join("list.json");
    let mut list: Vec<Listed> = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    for one in &mut list {
        let parts = [&one.tissue, &one.disease, &one.organism, &one.assay];
        let mut words: Vec<&str> = parts.into_iter().flatten().map(String::as_str).collect();
        words.extend([one.title.as_str(), &one.collection]);
        words.extend(one.paper.as_deref());
        words.extend(one.organism.iter().map(|name| species(name)));
        one.words = words.join(" ").to_lowercase();
    }
    let changed = std::fs::metadata(&path).ok()?.modified().ok()?;
    let age = changed.elapsed().unwrap_or_default().as_secs() / (24 * 60 * 60);
    Some((list, age))
}

fn species(name: &str) -> &str {
    let known = SPECIES.iter().find(|(latin, _)| *latin == name);
    known.map_or(name, |(_, short)| short)
}

/// Bytes as they are read at a glance.
fn large(bytes: u64) -> String {
    match bytes as f64 {
        b if b >= 1e9 => format!("{:.1} GB", b / 1e9),
        b => format!("{:.0} MB", (b / 1e6).max(1.)),
    }
}

/// One of some labels, that which was searched for if there is one, and how many more there are.
fn one_of(labels: &[String], typed: &str) -> Option<String> {
    let typed = typed.to_lowercase();
    let asked = |label: &&String| {
        let label = label.to_lowercase();
        typed.split_whitespace().any(|word| label.contains(word))
    };
    let label = labels.iter().find(asked).or(labels.first())?;
    let label = clip(species(label), 30);
    Some(match labels.len() {
        1 => label,
        n => format!("{label} +{}", n - 1),
    })
}

/// "Zatzman et al. (2026) Cancer Cell" as "Zatzman 2026".
fn paper(label: &str) -> String {
    let short = label.split(')').next().unwrap_or(label);
    short.replace(" et al.", "").replace('(', "")
}

fn about(one: &Listed, typed: &str) -> String {
    let labels = [&one.tissue, &one.disease, &one.organism, &one.assay];
    let labels = labels.into_iter().filter_map(|l| one_of(l, typed));
    let all: Vec<String> = one
        .paper
        .as_deref()
        .map(paper)
        .into_iter()
        .chain(labels)
        .collect();
    clip(&all.join(" · "), ABOUT)
}

impl Viewer {
    /// Brings up the sheet, with the list there is, and has that renewed if it is old.
    pub fn search_public(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        (self.making, self.exporting) = (None, None);
        if self.public.is_none() {
            let input = cx.new(|cx| TextInput::new("Tissue, disease, species, paper", cx));
            let _typed =
                cx.subscribe_in(
                    &input,
                    window,
                    |this, input, event, window, cx| match event {
                        InputEvent::Changed => {
                            let typed = input.read(cx).text().to_string();
                            if let Some(sheet) = &mut this.public {
                                sheet.error = None;
                                sheet.search(&typed);
                                sheet.scroll.scroll_to_item(0, ScrollStrategy::Top);
                            }
                            cx.notify();
                        }
                        InputEvent::Submit => this.get_public(cx),
                        InputEvent::Cancel => this.stop_public(window, cx),
                        InputEvent::Up => this.step_public(-1, cx),
                        InputEvent::Down => this.step_public(1, cx),
                    },
                );
            self.public = Some(Public {
                input,
                _typed,
                scroll: UniformListScrollHandle::new(),
                data: engine::new_dataset(),
                list: Arc::default(),
                age: None,
                found: Vec::new(),
                chosen: None,
                here: HashMap::new(),
                parts: HashMap::new(),
                free: None,
                room: 1,
                listing: None,
                unlisted: false,
                request: None,
                progress: Progress::new(""),
                error: None,
            });
            self.read_public(cx);
            self.look_at_public(cx);
            self.renew_public(cx);
        }
        if let Some(sheet) = &self.public {
            window.focus(&sheet.input.read(cx).focus_handle(cx));
        }
        cx.notify();
    }

    fn read_public(&mut self, cx: &mut Context<Self>) {
        let read = cx.background_executor().spawn(async { read_list() });
        cx.spawn(async move |this, cx| {
            let Some((list, age)) = read.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let Some(sheet) = &mut this.public else {
                    return;
                };
                // The same dataset stays chosen in another list.
                let chosen = sheet.dataset().map(|one| one.version.clone());
                sheet.chosen = chosen.and_then(|v| list.iter().position(|one| one.version == v));
                (sheet.list, sheet.age) = (Arc::new(list), Some(age));
                let typed = sheet.input.read(cx).text().to_string();
                sheet.search(&typed);
                cx.notify();
            });
        })
        .detach();
    }

    /// Has the engine fetch the list, which it does only if that is old.
    fn renew_public(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.public.as_mut().filter(|s| s.listing.is_none()) else {
            return;
        };
        let data = sheet.data;
        let (request, mut answers) = engine::shared().ask(data, "datasets", json!({}));
        (sheet.listing, sheet.error) = (Some(request), None);
        sheet.unlisted = false;
        sheet.progress = Progress::new("Asking CELLxGENE for its list");
        cx.spawn(async move |this, cx| {
            while let Some(answer) = answers.next().await {
                let _ = this.update(cx, |this, cx| {
                    let Some(sheet) = this.public.as_mut().filter(|s| s.data == data) else {
                        return;
                    };
                    match answer {
                        // A download that was begun meanwhile says how far it is itself.
                        Answer::Progress { .. } if sheet.request.is_some() => {}
                        Answer::Progress { text, fraction, .. } => {
                            sheet.progress.take(text, fraction);
                        }
                        Answer::Done(mut value) => {
                            sheet.listing = None;
                            sheet.take(&mut value);
                            if value["fetched"].as_bool() == Some(true) {
                                this.read_public(cx);
                            }
                        }
                        Answer::Failed { error, .. } => {
                            sheet.listing = None;
                            // The list from before does until then.
                            if sheet.request.is_none() {
                                (sheet.unlisted, sheet.error) = (true, Some(error.into()));
                            }
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Asks what is here, before the list is, and again after a download was stopped.
    fn look_at_public(&mut self, cx: &mut Context<Self>) {
        self.ask_public("downloaded", json!({}), cx);
    }

    fn ask_public(&mut self, op: &str, with: Value, cx: &mut Context<Self>) {
        let Some(data) = self.public.as_ref().map(|s| s.data) else {
            return;
        };
        let (_, answers) = engine::shared().ask(data, op, with);
        cx.spawn(async move |this, cx| {
            let Some(answer) = dataset::answer(answers).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(sheet) = this.public.as_mut().filter(|s| s.data == data) {
                    match answer {
                        Ok(mut value) => sheet.take(&mut value),
                        Err(failure) => sheet.error = Some(failure.error.into()),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn step_public(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(sheet) = self.public.as_mut().filter(|s| s.request.is_none()) else {
            return;
        };
        let at = sheet.found.iter().position(|i| Some(*i) == sheet.chosen);
        let next = at.and_then(|at| at.checked_add_signed(by));
        if let Some(next) = next.filter(|next| *next < sheet.found.len()) {
            (sheet.chosen, sheet.error) = (Some(sheet.found[next]), None);
            sheet.scroll.scroll_to_item(next, ScrollStrategy::Center);
            cx.notify();
        }
    }

    /// Opens the dataset chosen, and downloads it first if it is not here.
    pub(super) fn get_public(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.public.as_mut().filter(|s| s.request.is_none()) else {
            return;
        };
        let Some(version) = sheet.dataset().map(|one| one.version.clone()) else {
            return;
        };
        if let Some(path) = sheet.here.get(&version).cloned() {
            self.public = None;
            return self.reopen(&path, cx);
        }
        if sheet.lacks().is_some() {
            return;
        }
        let data = sheet.data;
        // One thing at a time is done for the sheet, and this one is waited for.
        if let Some(listing) = sheet.listing {
            engine::shared().cancel(data, listing);
        }
        let with = json!({ "version": version });
        let (request, mut answers) = engine::shared().ask(data, "download", with);
        (sheet.request, sheet.error) = (Some(request), None);
        sheet.progress = Progress::new("Asking CELLxGENE for it");
        cx.spawn(async move |this, cx| {
            while let Some(answer) = answers.next().await {
                let _ = this.update(cx, |this, cx| {
                    let Some(sheet) = this.public.as_mut().filter(|s| s.data == data) else {
                        return;
                    };
                    match answer {
                        Answer::Progress { text, fraction, .. } => {
                            if sheet.progress.text != "Stopping" {
                                sheet.progress.take(text, fraction);
                            }
                        }
                        Answer::Done(value) => {
                            sheet.request = None;
                            this.public = None;
                            this.reopen(value["path"].as_str().unwrap_or_default(), cx);
                        }
                        Answer::Failed { error, stopped, .. } => {
                            sheet.request = None;
                            sheet.error = (!stopped).then(|| error.into());
                            this.look_at_public(cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Stops the download, or closes the sheet where there is none.
    fn stop_public(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sheet) = &mut self.public {
            // It answers for itself once it has stopped.
            if let Some(request) = sheet.request {
                engine::shared().cancel(sheet.data, request);
                sheet.progress = Progress::new("Stopping");
                return cx.notify();
            }
        }
        self.public = None;
        window.focus(&self.focus);
        cx.notify();
    }

    // -- the sheet -----------------------------------------------------------------------

    pub(super) fn public_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let sheet = self.public.as_ref()?;
        let working = sheet.request.is_some();
        let small = |text: String| {
            div()
                .text_size(px(10.5))
                .text_color(theme::muted())
                .child(text)
        };
        let title = div()
            .flex_1()
            .text_size(px(12.5))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme::ink())
            .child("CELLxGENE");
        let updated = match sheet.age {
            _ if working => None,
            _ if sheet.listing.is_some() && !sheet.list.is_empty() => {
                // The sheet is not drawn all the time meanwhile, but each time the engine says something.
                let far = Some(sheet.progress.said()).filter(|far| !far.is_empty());
                let said = ["Updating the list".to_string()].into_iter().chain(far);
                Some(said.collect::<Vec<_>>().join(" · "))
            }
            None => None,
            Some(0) => Some("Updated today".into()),
            Some(1) => Some("Updated yesterday".into()),
            Some(days) => Some(format!("Updated {days} days ago")),
        };
        // There is a list, but not the latest. Without any, this is the button below.
        let again = (sheet.unlisted && !working && !sheet.list.is_empty()).then(|| {
            secondary("public-renew", "Update", "Get the list again")
                .on_click(cx.listener(|this, _, _, cx| this.renew_public(cx)))
        });
        let typed = sheet.input.read(cx).text().to_string();
        let progress = || {
            (sheet.progress.lines())
                .debug_selector(|| "public-progress".into())
                .pt(px(10.))
        };
        let body = if working {
            let line = sheet.dataset().map(|one| line(one, &typed, false, true));
            div().children(line).child(progress())
        } else if sheet.list.is_empty() {
            match sheet.listing {
                Some(_) => div().child(progress()),
                None => div(),
            }
        } else {
            self.public_list(sheet, typed, cx)
        };
        let one = sheet.dataset().filter(|_| !working);
        let here = one.is_some_and(|one| sheet.here.contains_key(&one.version));
        let part = one.and_then(|one| sheet.parts.get(&one.version).copied());
        let lacks = sheet.lacks().filter(|_| !working);
        let said = match (one, part) {
            (None, _) => String::new(),
            _ if lacks.is_some() => format!(
                "Needs {}, {} free",
                large(lacks.unwrap_or(0)),
                large(sheet.free.unwrap_or(0))
            ),
            _ if here => "Downloaded".into(),
            (Some(one), Some(part)) => format!("{} of {} is here", large(part), large(one.size)),
            (Some(one), None) => match sheet.free {
                Some(free) => format!("{} to download · {} free", large(one.size), large(free)),
                None => format!("{} to download", large(one.size)),
            },
        };
        let go = match one {
            _ if working => None,
            None if sheet.list.is_empty() && sheet.listing.is_none() => Some(
                primary("public-again", "Try again", "Get the list of datasets")
                    .on_click(cx.listener(|this, _, _, cx| this.renew_public(cx))),
            ),
            None => None,
            Some(_) => {
                let (name, says) = match (here, part) {
                    (true, _) => ("Open", "Open the dataset"),
                    (_, Some(_)) => ("Resume", "Download the rest, and open it"),
                    _ => ("Download", "Download the dataset and open it"),
                };
                Some(
                    primary("public-go", name, says)
                        .when(lacks.is_some(), |d| d.opacity(0.4))
                        .when(lacks.is_none(), |d| {
                            d.on_click(cx.listener(|this, _, _, cx| this.get_public(cx)))
                        }),
                )
            }
        };
        let drop = part.filter(|_| !here).zip(one).map(|(_, one)| {
            let with = json!({ "version": one.version });
            secondary("public-drop", "Delete", "Delete what is here of it").on_click(
                cx.listener(move |this, _, _, cx| {
                    this.ask_public("drop_download", with.clone(), cx)
                }),
            )
        });
        let stop = match working {
            true => secondary("public-cancel", "Stop", "Stop, and keep what is here"),
            false => secondary("public-cancel", "Cancel", "Close without downloading"),
        };
        let field = div()
            .px(px(9.))
            .py(px(5.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme::border_focus())
            .text_size(px(11.5))
            .child(sheet.input.clone());
        let card =
            div()
                .debug_selector(|| "public".into())
                .w(px(WIDTH))
                .max_w_full()
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(11.))
                .bg(theme::surface())
                .border_1()
                .border_color(theme::border())
                .shadow_lg()
                .on_mouse_down(MouseButton::Left, swallow)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(title)
                        .gap(px(10.))
                        .children(updated.map(small))
                        .children(again),
                )
                .when(!working && !sheet.list.is_empty(), |d| d.child(field))
                .child(body)
                .children(
                    sheet
                        .error
                        .clone()
                        .map(|e| small(e.to_string()).text_color(theme::danger())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pt(px(4.))
                        .child(
                            small(said)
                                .flex_1()
                                .when(lacks.is_some(), |d| d.text_color(theme::danger())),
                        )
                        .children(drop)
                        .child(stop.on_click(
                            cx.listener(|this, _, window, cx| this.stop_public(window, cx)),
                        ))
                        .children(go),
                );
        Some(
            div()
                .absolute()
                .inset_0()
                .p(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::paper().opacity(0.6))
                .occlude()
                .child(card),
        )
    }

    /// The datasets found, of which only those in sight are drawn.
    fn public_list(&self, sheet: &Public, typed: String, cx: &mut Context<Self>) -> gpui::Div {
        let count = sheet.found.len();
        let head = |text: &'static str, width: f32| {
            div().w(px(width)).flex_none().text_right().child(text)
        };
        let rows = uniform_list(
            "public-list",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(sheet) = &this.public else {
                    return Vec::new();
                };
                let shown = range.filter_map(|at| {
                    let i = *sheet.found.get(at)?;
                    let one = sheet.list.get(i)?;
                    let here = sheet.here.contains_key(&one.version);
                    let (chosen, name) = (sheet.chosen == Some(i), format!("public-{at}"));
                    Some(
                        line(one, &typed, here, chosen)
                            .id(("public", i))
                            .debug_selector(move || name)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::sunken()))
                            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                if let Some(sheet) = &mut this.public {
                                    (sheet.chosen, sheet.error) = (Some(i), None);
                                }
                                if e.click_count() == 2 {
                                    this.get_public(cx);
                                }
                                cx.notify();
                            })),
                    )
                });
                shown.collect()
            }),
        )
        .track_scroll(sheet.scroll.clone())
        // It keeps its height, or the sheet would jump while one types.
        .h(px(LINE * IN_SIGHT));
        let found = match count {
            0 => "No dataset has all of these words".into(),
            1 => "1 dataset".into(),
            n => format!("{} datasets, newest first", thousands(n)),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .px(px(8.))
                    .text_size(px(10.5))
                    .text_color(theme::muted())
                    .child(div().flex_1().child(found))
                    .child(head("Cells", CELLS))
                    .child(head("Size", SIZE)),
            )
            .child(rows)
    }

    #[cfg(debug_assertions)]
    pub(super) fn type_public(&mut self, words: &str, cx: &mut Context<Self>) {
        if let Some(sheet) = &self.public {
            let words = words.to_string();
            sheet
                .input
                .update(cx, |field, cx| field.set_text(words, cx));
        }
    }

    /// What the sheet has, for tests: how many were found, the title of the one chosen, whether it
    /// is here and how much of it is, and what is wrong.
    #[cfg(test)]
    pub fn public_seen(&self) -> Option<Sheet> {
        let sheet = self.public.as_ref()?;
        let one = sheet.dataset();
        Some(Sheet {
            found: sheet.found.len(),
            title: one.map(|one| one.title.clone()),
            here: one.is_some_and(|one| sheet.here.contains_key(&one.version)),
            part: one.and_then(|one| sheet.parts.get(&one.version).copied()),
            known: sheet.free.is_some() && sheet.listing.is_none(),
            working: sheet.request.is_some(),
            error: sheet.error.as_ref().map(|e| e.to_string()),
        })
    }
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub found: usize,
    pub title: Option<String>,
    pub here: bool,
    pub part: Option<u64>,
    pub known: bool,
    pub working: bool,
    pub error: Option<String>,
}

/// A dataset, on two lines.
fn line(one: &Listed, typed: &str, here: bool, chosen: bool) -> gpui::Div {
    let number = |text: String, width: f32| {
        div()
            .w(px(width))
            .flex_none()
            .text_right()
            .font_family(theme::MONO)
            .text_size(px(10.5))
            .text_color(theme::muted())
            .child(text)
    };
    div()
        .w_full()
        .h(px(LINE))
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .rounded(px(6.))
        .when(chosen, |d| d.bg(theme::sunken()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(16.))
                        .text_color(if chosen { theme::ink() } else { theme::text() })
                        .child(clip(&one.title, TITLE)),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .line_height(px(15.))
                        .text_color(theme::muted())
                        .child(about(one, typed)),
                ),
        )
        .child(number(thousands(one.cells), CELLS))
        .child(number(
            if here { "here".into() } else { large(one.size) },
            SIZE,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_searched_for_is_what_is_shown_of_many() {
        let tissues = ["liver", "Lung", "neck"].map(String::from);
        assert_eq!(one_of(&tissues, "lung cancer").unwrap(), "Lung +2");
        assert_eq!(one_of(&tissues, "").unwrap(), "liver +2");
        assert_eq!(one_of(&["Mus musculus".into()], "").unwrap(), "mouse");
        assert_eq!(one_of(&[], "lung"), None);
        assert_eq!(paper("Zatzman et al. (2026) Cancer Cell"), "Zatzman 2026");
        assert_eq!(
            (large(53_187_995_660), large(4_396_687)),
            ("53.2 GB".into(), "4 MB".into())
        );
    }
}
