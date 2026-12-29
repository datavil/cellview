//! Several samples made into one dataset. Choosing or dropping more than one file brings up a
//! table with a line for each: what its sample is called, what it is described by, such as the
//! week, and how many cells it adds. The engine makes one file of them, which is then opened.

use super::*;

const WIDTH: f32 = 660.;
/// How high the lines get before they scroll, with half a line in sight to show that there are more.
const LINES: f32 = 345.;
/// How wide a column the user adds is, and that of the cells.
const COLUMN: f32 = 84.;
const CELLS: f32 = 62.;
/// More columns do not fit. The names of the files need the room.
const MOST: usize = 4;

/// A field, and what keeps it listened to.
struct Field {
    input: Entity<TextInput>,
    _watch: Subscription,
}

impl Field {
    fn text(&self, cx: &App) -> String {
        self.input.read(cx).text().trim().to_string()
    }
}

struct Line {
    path: PathBuf,
    name: Field,
    /// One for each column.
    values: Vec<Field>,
    /// How many cells it adds and how many barcodes are empty, or why it cannot be read.
    seen: Option<Result<(usize, usize), SharedString>>,
}

/// The table.
pub(super) struct Combining {
    lines: Vec<Line>,
    columns: Vec<Field>,
    /// The engine's number for what is asked here, which is about no file that is open.
    data: u64,
    /// The number of the request that combines them, and how far it is.
    request: Option<u64>,
    text: SharedString,
    fraction: Option<f32>,
    error: Option<SharedString>,
}

impl Drop for Combining {
    fn drop(&mut self) {
        engine::shared().close(self.data);
    }
}

impl Viewer {
    /// Puts files in the table, which is brought up if it is not there.
    pub fn combine_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = None;
        (self.making, self.exporting) = (None, None);
        let table = self.combining.get_or_insert_with(|| Combining {
            lines: Vec::new(),
            columns: Vec::new(),
            data: engine::new_dataset(),
            request: None,
            text: SharedString::default(),
            fraction: None,
            error: None,
        });
        if table.request.is_some() {
            return;
        }
        table.error = None;
        let (first, columns) = (table.lines.len(), table.columns.len());
        for path in paths {
            let path = std::path::absolute(&path).unwrap_or(path);
            let there = |table: &Combining| table.lines.iter().any(|l| l.path == path);
            if self.combining.as_ref().is_some_and(there) {
                continue;
            }
            let name = self.field("Sample", window, cx);
            let values = (0..columns).map(|_| self.field("", window, cx)).collect();
            if let Some(table) = &mut self.combining {
                table.lines.push(Line {
                    path,
                    name,
                    values,
                    seen: None,
                });
            }
        }
        self.name_lines(first, window, cx);
        self.count_next(cx);
        cx.notify();
    }

    fn field(&mut self, hint: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Field {
        let field = cx.new(|cx| TextInput::new(hint, cx));
        let _watch = cx.subscribe_in(&field, window, |this, field, event, window, cx| {
            match event {
                InputEvent::Submit | InputEvent::Down => this.step_line(field, 1, window, cx),
                InputEvent::Up => this.step_line(field, -1, window, cx),
                InputEvent::Cancel => this.stop_combining(window, cx),
                InputEvent::Changed => {
                    if let Some(table) = &mut this.combining {
                        table.error = None;
                    }
                }
            }
            cx.notify();
        });
        Field {
            input: field,
            _watch,
        }
    }

    /// Asks a question of the table, whose answer is dropped once another is there.
    fn ask_table(
        &mut self,
        op: &str,
        with: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Value, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(data) = self.combining.as_ref().map(|t| t.data) else {
            return;
        };
        let (_, answers) = engine::shared().ask(data, op, with);
        cx.spawn_in(window, async move |this, cx| {
            let Some(Ok(value)) = dataset::answer(answers).await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if this.combining.as_ref().is_some_and(|t| t.data == data) {
                    then(this, value, window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Fills in what the names of the files tell, from some line on, where nothing was typed.
    fn name_lines(&mut self, first: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(table) = &self.combining else { return };
        let paths: Vec<_> = table.lines.iter().map(|l| l.path.clone()).collect();
        let with = json!({ "paths": paths });
        self.ask_table(
            "suggest_samples",
            with,
            window,
            cx,
            move |this, told, window, cx| {
                let all = told["columns"].as_array().into_iter().flatten();
                for column in all {
                    let name = column["name"].as_str().unwrap_or_default().to_string();
                    let Some(table) = &this.combining else { return };
                    let at = table.columns.iter().position(|c| c.text(cx) == name);
                    // Only once: one the user has renamed is not to come back.
                    if at.is_none() && (first > 0 || !this.add_column(&name, window, cx)) {
                        continue;
                    }
                    let Some(table) = &this.combining else { return };
                    let at = at.unwrap_or(table.columns.len() - 1);
                    fill(table, &paths, &column["values"], cx, |line| {
                        &line.values[at]
                    });
                }
                if let Some(table) = &this.combining {
                    fill(table, &paths, &told["names"], cx, |line| &line.name);
                }
            },
        );
    }

    /// Asks how many cells the next file has that this is not known of.
    fn count_next(&mut self, cx: &mut Context<Self>) {
        let Some(table) = &self.combining else { return };
        let Some(line) = table.lines.iter().find(|l| l.seen.is_none()) else {
            return;
        };
        let (data, path) = (table.data, line.path.clone());
        let (_, answers) = engine::shared().ask(data, "look_at", json!({ "path": path }));
        cx.spawn(async move |this, cx| {
            let Some(answer) = dataset::answer(answers).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let Some(table) = this.combining.as_mut().filter(|t| t.data == data) else {
                    return;
                };
                let number = |v: &Value| v.as_u64().unwrap_or(0) as usize;
                let seen = match answer {
                    Ok(value) => Ok((number(&value["cells"]), number(&value["empty"]))),
                    Err(f) => Err(f.error.into()),
                };
                // Another question may have been asked about it meanwhile.
                let line = table.lines.iter_mut().find(|l| l.path == path);
                if let Some(line) = line.filter(|l| l.seen.is_none()) {
                    line.seen = Some(seen);
                }
                if table.request.is_none() {
                    this.count_next(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Adds a column, and says whether there was room for it.
    fn add_column(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(table) = &self.combining else {
            return false;
        };
        if table.columns.len() >= MOST {
            return false;
        }
        let lines = table.lines.len();
        let title = self.field("Name", window, cx);
        title
            .input
            .update(cx, |field, cx| field.set_text(name.to_string(), cx));
        let values: Vec<_> = (0..lines).map(|_| self.field("", window, cx)).collect();
        if let Some(table) = &mut self.combining {
            table.columns.push(title);
            for (line, value) in table.lines.iter_mut().zip(values) {
                line.values.push(value);
            }
        }
        true
    }

    /// Goes to the field above or below, as in a spreadsheet.
    fn step_line(
        &mut self,
        from: &Entity<TextInput>,
        by: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(table) = &self.combining else { return };
        let columns = (0..=table.columns.len()).map(|c| table.column(c));
        for column in columns {
            let Some(at) = column.iter().position(|f| *f == from) else {
                continue;
            };
            if let Some(next) = at.checked_add_signed(by).and_then(|at| column.get(at)) {
                go_to(next, window, cx);
            }
            return;
        }
    }

    /// Goes to the next field, or the one before.
    fn step_field(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(table) = &self.combining else { return };
        let columns: Vec<_> = (0..=table.columns.len()).map(|c| table.column(c)).collect();
        // The titles are in a line of their own, and that of the samples has no field.
        let titles = columns.iter().filter(|c| c.len() > table.lines.len());
        let mut all: Vec<_> = titles.map(|c| c[0]).collect();
        for line in &table.lines {
            all.push(&line.name.input);
            all.extend(line.values.iter().map(|v| &v.input));
        }
        let here = all
            .iter()
            .position(|f| f.read(cx).focus_handle(cx).is_focused(window));
        let next = match (here, back) {
            (Some(at), false) => (at + 1) % all.len(),
            (Some(at), true) => (at + all.len() - 1) % all.len(),
            (None, _) => 0,
        };
        if let Some(field) = all.get(next) {
            go_to(field, window, cx);
        }
    }

    fn stop_combining(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(table) = &mut self.combining {
            // It answers for itself once it has stopped, and the table stays as it was.
            if let Some(request) = table.request {
                engine::shared().cancel(table.data, request);
                (table.text, table.fraction) = ("Stopping".into(), None);
                return cx.notify();
            }
        }
        self.combining = None;
        window.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn combine_now(&mut self, cx: &mut Context<Self>) {
        let Some(table) = self.combining.as_mut().filter(|t| t.request.is_none()) else {
            return;
        };
        let files = table
            .lines
            .iter()
            .map(|line| json!({ "path": line.path, "name": line.name.text(cx) }));
        let columns = table.columns.iter().enumerate().map(|(i, column)| {
            let values = table.lines.iter().map(|line| line.values[i].text(cx));
            json!({ "name": column.text(cx), "values": values.collect::<Vec<_>>() })
        });
        let with = json!({
            "files": files.collect::<Vec<_>>(),
            "columns": columns.collect::<Vec<_>>(),
        });
        let data = table.data;
        let (request, mut answers) = engine::shared().ask(data, "combine", with);
        (table.request, table.error) = (Some(request), None);
        (table.text, table.fraction) = ("Reading the samples".into(), None);
        cx.spawn(async move |this, cx| {
            while let Some(answer) = answers.next().await {
                let _ = this.update(cx, |this, cx| {
                    let Some(table) = this.combining.as_mut().filter(|t| t.data == data) else {
                        return;
                    };
                    match answer {
                        Answer::Progress { text, fraction, .. } => {
                            if table.text != "Stopping" {
                                (table.text, table.fraction) = (text.into(), fraction);
                            }
                        }
                        Answer::Done(value) => {
                            this.combining = None;
                            this.reopen(value["path"].as_str().unwrap_or_default(), cx);
                        }
                        Answer::Failed { error, stopped, .. } => {
                            table.request = None;
                            table.error = (!stopped).then(|| error.into());
                            this.count_next(cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    // -- the table -----------------------------------------------------------------------

    pub(super) fn combining_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let table = self.combining.as_ref()?;
        let working = table.request.is_some();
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
            .child(match table.lines.len() {
                0 | 1 => "Combine samples".to_string(),
                n if working => format!("Combining {n} samples"),
                n => format!("Combine {n} samples"),
            });
        let add = secondary("combine-add", "+ Files", "Add more samples")
            .on_click(cx.listener(|this, _, window, cx| this.prompt_combine(window, cx)));
        let more = secondary(
            "combine-column",
            "+ Column",
            "Such as week, donor or treatment",
        )
        .on_click(cx.listener(|this, _, window, cx| {
            if this.add_column("", window, cx) {
                if let Some(title) = this.combining.as_ref().and_then(|t| t.columns.last()) {
                    go_to(&title.input, window, cx);
                }
            }
            cx.notify();
        }));
        let head =
            row()
                .pr(px(10.))
                .child(small("File".into()).flex_1())
                .child(small("Sample".into()).flex_1())
                .children(
                    table.columns.iter().enumerate().map(|(i, column)| {
                        typed(format!("combine-title-{i}"), column).w(px(COLUMN))
                    }),
                )
                .child(small("Cells".into()).w(px(CELLS)).text_right())
                .child(div().w(px(14.)));
        let lines = table
            .lines
            .iter()
            .enumerate()
            .map(|(i, line)| self.line(i, line, cx));
        let lines: Vec<_> = lines.collect();
        let failed = table
            .lines
            .iter()
            .find_map(|l| l.seen.as_ref()?.as_ref().err().cloned());
        let error = table.error.clone().or(failed);
        let sum = |part: fn(&(usize, usize)) -> usize| -> usize {
            let seen = table
                .lines
                .iter()
                .filter_map(|l| l.seen.as_ref()?.as_ref().ok());
            seen.map(part).sum()
        };
        let (cells, empty) = (sum(|s| s.0), sum(|s| s.1));
        let counted = table.lines.iter().all(|l| l.seen.is_some());
        let said = match counted {
            false => "Counting cells".into(),
            true => format!("{} cells", thousands(cells)),
        };
        let percent = table.fraction.map(|f| format!("{:.0}%", f * 100.));
        let progress = working.then(|| {
            div()
                .debug_selector(|| "combine-progress".into())
                .pt(px(6.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(progress_bar(table.fraction))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(12.))
                        .text_color(theme::ink())
                        // It breathes, so that a long step is not taken for a stop.
                        .child(div().child(table.text.clone()).with_animation(
                            "breathe",
                            Animation::new(Duration::from_millis(1600)).repeat(),
                            |el, delta| {
                                let wave = (delta * std::f32::consts::TAU).cos();
                                el.opacity(0.7 + 0.3 * wave)
                            },
                        ))
                        .children(percent.map(|p| {
                            div()
                                .font_family(theme::MONO)
                                .text_size(px(11.5))
                                .text_color(theme::muted())
                                .child(p)
                        })),
                )
        });
        let ready = table.lines.len() > 1 && !working;
        let sheet = div()
            .debug_selector(|| "combining".into())
            .w(px(WIDTH))
            .max_w_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(7.))
            .rounded(px(11.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, swallow)
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "tab" && !e.keystroke.modifiers.control {
                    cx.stop_propagation();
                    this.step_field(e.keystroke.modifiers.shift, window, cx);
                }
            }))
            .child(row().child(title).when(!working, |d| {
                d.when(table.columns.len() < MOST, |d| d.child(more))
                    .child(add)
            }))
            .child(head)
            .child(
                div()
                    .id("combine-lines")
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .max_h(px(LINES))
                    .pr(px(10.))
                    .overflow_y_scroll()
                    .when(working, |d| d.opacity(0.4))
                    .children(lines),
            )
            .when(empty > 0, |d| {
                d.child(
                    small(format!(
                        "{} empty droplets left out (under 200 genes)",
                        thousands(empty)
                    ))
                    .debug_selector(|| "combine-empty".into()),
                )
            })
            .children(progress)
            .children(error.map(|e| small(e.to_string()).text_color(theme::danger())))
            .child(
                row()
                    .pt(px(6.))
                    .child(small(said).flex_1())
                    .child(
                        match working {
                            true => {
                                secondary("combine-cancel", "Stop", "Stop, and keep this table")
                            }
                            false => {
                                secondary("combine-cancel", "Cancel", "Close without combining")
                            }
                        }
                        .on_click(
                            cx.listener(|this, _, window, cx| this.stop_combining(window, cx)),
                        ),
                    )
                    .child(
                        primary("combine-go", "Combine", "Open them as one dataset")
                            .when(!ready, |d| d.opacity(0.4))
                            .when(ready, |d| {
                                d.on_click(cx.listener(|this, _, _, cx| this.combine_now(cx)))
                            }),
                    ),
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
                .child(sheet),
        )
    }

    fn line(&self, i: usize, line: &Line, cx: &mut Context<Self>) -> gpui::AnyElement {
        let file = line.path.file_name().unwrap_or(line.path.as_os_str());
        let (path, place) = (line.path.clone(), line.path.display().to_string());
        let cells = match &line.seen {
            None => "…".into(),
            Some(Ok((cells, _))) => thousands(*cells),
            Some(Err(_)) => "none".into(),
        };
        let failed = matches!(line.seen, Some(Err(_)));
        let values = line.values.iter().enumerate();
        row()
            .child(
                div()
                    .id(("combine-file", i))
                    .flex_1()
                    .min_w_0()
                    .text_size(px(11.))
                    .text_color(if failed {
                        theme::danger()
                    } else {
                        theme::muted()
                    })
                    .tooltip(tip(place))
                    .child(clip(&file.to_string_lossy(), 30)),
            )
            .child(typed(format!("combine-name-{i}"), &line.name).flex_1())
            .children(
                values
                    .map(|(c, value)| typed(format!("combine-value-{c}-{i}"), value).w(px(COLUMN))),
            )
            .child(
                div()
                    .w(px(CELLS))
                    .flex_none()
                    .text_right()
                    .font_family(theme::MONO)
                    .text_size(px(10.5))
                    .text_color(theme::muted())
                    .child(cells),
            )
            .child(
                div()
                    .id(("combine-drop", i))
                    .debug_selector(move || format!("combine-drop-{i}"))
                    .w(px(14.))
                    .flex_none()
                    .text_center()
                    .text_color(theme::faint())
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme::ink()))
                    .tooltip(tip("Leave this sample out"))
                    .child("×")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(table) = this.combining.as_mut().filter(|t| t.request.is_none())
                        {
                            table.lines.retain(|l| l.path != path);
                            table.error = None;
                        }
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// What the table has, for tests: the names, the titles with their values, and the cells.
    #[cfg(test)]
    pub fn combining_seen(&self, cx: &App) -> Option<Table> {
        let table = self.combining.as_ref()?;
        let line = |l: &Line| l.seen.clone().and_then(Result::ok).map(|s| s.0);
        let columns = table.columns.iter().enumerate().map(|(i, c)| {
            let values = table.lines.iter().map(|l| l.values[i].text(cx));
            (c.text(cx), values.collect())
        });
        Some(Table {
            names: table.lines.iter().map(|l| l.name.text(cx)).collect(),
            columns: columns.collect(),
            cells: table.lines.iter().map(line).collect(),
            error: table.error.as_ref().map(|e| e.to_string()),
        })
    }
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub names: Vec<String>,
    pub columns: Vec<(String, Vec<String>)>,
    pub cells: Vec<Option<usize>>,
    pub error: Option<String>,
}

impl Combining {
    /// The fields of a column, from the top: that of the names, and then those that were added,
    /// which have their title first.
    fn column(&self, which: usize) -> Vec<&Entity<TextInput>> {
        match which.checked_sub(1) {
            None => self.lines.iter().map(|l| &l.name.input).collect(),
            Some(i) => std::iter::once(&self.columns[i].input)
                .chain(self.lines.iter().map(|l| &l.values[i].input))
                .collect(),
        }
    }
}

/// Puts what was told of some files in a field of theirs, where nothing was typed.
fn fill(
    table: &Combining,
    paths: &[PathBuf],
    told: &Value,
    cx: &mut Context<Viewer>,
    which: impl Fn(&Line) -> &Field,
) {
    for (path, text) in paths.iter().zip(told.as_array().into_iter().flatten()) {
        let line = table.lines.iter().find(|l| l.path == *path).map(&which);
        if let Some(field) = line.filter(|f| f.text(cx).is_empty()) {
            let text = text.as_str().unwrap_or_default().to_string();
            field.input.update(cx, |field, cx| field.set_text(text, cx));
        }
    }
}

fn go_to(field: &Entity<TextInput>, window: &mut Window, cx: &mut Context<Viewer>) {
    let focus = field.read(cx).focus_handle(cx);
    window.focus(&focus);
    field.update(cx, |field, cx| field.select_everything(cx));
}

fn row() -> gpui::Div {
    div().flex().flex_none().items_center().gap(px(8.))
}

fn typed(selector: String, field: &Field) -> gpui::Div {
    div()
        .debug_selector(move || selector)
        .flex_none()
        .min_w_0()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(5.))
        .border_1()
        .border_color(theme::border())
        .bg(theme::surface())
        .text_size(px(11.))
        .child(field.input.clone())
}
