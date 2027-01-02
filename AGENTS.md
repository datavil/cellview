# Working on cellview

A single-cell analysis app: a GPUI window (`gpui` 0.2.2) over one long-lived Python process.
Cytoplex does the analysis, Cellestial the plots, ggrust draws them. The look follows profold.
Its users are biologists, so what it shows has to be right before it is fast or pretty.

## How to work

1. **Correct first.** Never trade a right number for speed or looks. Check a new or changed
   result against scanpy or a known answer (PBMC 3k is in `samples/`), and add a test. An
   approximation is offered to the user, never made silently.
2. **Be surgical.** Every changed line traces to the request; layouts, menus, keys and settings
   stay as they were unless asked. Report a bug found elsewhere, do not fix it in passing.
3. **Simple beats clever.** The least code that solves it: no options nobody asked for, no
   abstraction used once. If a small feature needs edits in many files, stop and say so.
4. **Ask when the design is open.** For how something should look, show one small change or a few
   screenshots of the real app and let the user choose. Never restyle the whole app at once.
5. **Fix it where it belongs.** A fault in Cytoplex (`../kyto`), Cellestial or ggrust, all
   repositories beside this one, is reported to the user, not worked around silently.
6. **Look at it yourself**, then hand it over: after a change to the window, build it, check it
   with screenshots, and leave it open for the user. Kill only processes you started.
7. **Read your diff as if it were faulty.** If a fix fails twice the same way, stop and ask.
8. **Commit on `main`, one commit per significant change, then push**, once its checks pass.
   The message says why. Stage your own files by name: other sessions may be at work here.

Update `CHANGELOG.md` and `docs/guide.md` when what a user sees changes. The guide has the words. `README.md` is for
the eye: pictures of the real app (`docs/pictures`), with a phrase under each, on public data of many cells. Some are
light and some dark, whatever the reader's theme, each map has another palette, and only some have the cells outlined.

The window is made for the human gaze. Say the least that is enough, in a phrase and not in a
sentence: a person glances at it, and does not read it as a model would.

## Where things are

Every file says at its head what it is for. Beyond that:

- `engine/cellview_engine.py` has the protocol at its head. It is embedded in the binary and
  written to `~/.cellview/engine` when it runs.
- The samples are listed in `src/ui/dataset.rs`. The UI tests are in `src/ui/workspace.rs`.

## Rules

- macOS on Apple silicon comes first: it has to work there, and only it is released and tested by CI. Windows and Linux come later, so spend no time on
  them unless asked, but do not close the way to them needlessly.
- Never change a file the user opened. Results go in the cache folder.
- Never block the main thread. Slow work goes to the engine or `cx.background_executor()`.
- What can be pressed says what it does while the pointer rests on it (`tip` in `parts.rs`): one phrase on
  one line, at most 40 letters, with no reasons or background. What is only a picture has its name over it (`named_tip`). That of a plot's option is in `ABOUT` of
  `cellview_options.py`.
- An error is shown by `trouble` in `parts.rs`, which has the button to copy it. Work that takes a while is a `Progress`
  (`progress.rs`): it says what is done, and a time left only when that was measured.
- A `RenderImage` that is replaced, or comes too late, goes through `window.drop_image`, or
  memory climbs with every plot (`stale` in `viewer.rs`).
- Files are written beside their place and moved there when whole.

### State

- A window has one `Dataset`. Whatever changes the data goes through it; a `Viewer` only copies
  what is known, in `follow`, and must never set those fields itself.
- The analysis is run from its code: `steps` in the engine writes it, `_planned` executes it,
  and the window and the saved script show the same text. Change a step there and nowhere else.
- The notebook is the script in cells: `cellview_notebook.py` only divides its lines. A new step needs its name in
  `HEADINGS` there, and a new part of `_script` a line in `heads`.
- An engine answer can be late: `ask` drops those about a file no longer open. Compare
  again when an answer depends on anything else that can change meanwhile.
- A file is open in one window at a time, as two would undo each other's work. `bring_forward` in
  `dataset.rs` shows the one that has it, and the engine locks the file's cache for as long as its
  `Dataset` is there, against a second copy of the app.
- What is put away on going back to the file is `aside` in `analysis.json`, and while an analysis is shown, what was
  made of the file before it. The run
  the one shown took the place of is `before` there, kept by `_replace` to compare them (`compare`). `_save` deletes
  every store that neither it nor those two name.
- `keep_up` runs every frame and asks for the plot as it should be now, one at a time. To
  change a plot, change the state and notify; do not ask for it.
- What is open is written to `session.json` for the next start, and to `looks/` for each file,
  whenever it changes. A new thing the user sets in a tab goes in `session` and `restore` of
  `viewer.rs`, or it is lost with the window.
- The t-SNE is not in `steps`, as it can take longer than they do. `add_tsne` makes it when it is first opened, by
  the code `_tsne_step` writes, and keeps it in the store of the analysis. Another analysis has none.
- Scores are columns the engine joins to the cells in `_apply_scores`, from the code
  `_score_step` writes, which a saved script has too. They are made again after each analysis.
- Groups that were split are columns the engine joins in `_apply_splits`, from the code
  `_split_step` writes. The steps are kept, not the cells, by the names Leiden gave the groups, and
  dropped with the clusters or the graph they were made on.
- The order of the cells along a trajectory is a column the engine joins in `_apply_trajectory`, from the
  code `_trajectory_step` writes. The cell it starts from is kept, and dropped with the graph.
- The activity of pathways and regulators are columns the engine joins in `_apply_activity`, from the code
  `_activity_step` writes. The tables of genes are listed in `NETWORKS` of `cellview_samples.py`, each by its
  MD5, and kept beside CellTypist's models. A saved script gets the rows it needs in a file beside it.
- Names given to groups are columns the engine joins in `_apply_names`, from the code `_naming`
  writes, one for each column that has any. What each is called only the engine knows, as a file can
  have the name already: the window reads it from `named`.
- The steps of the analysis are listed in the panel by `steps.rs`, by the name of what is done (Filtering,
  Clustering), each with its settings. The plots are a strip of icons
  at the left of the view (`plots` in `bar.rs`), and the pages about the analysis one at its right (`report`), each in a column of its own (`STRIP`). The bar under the view
  has only what belongs to the plot shown, on one row by `fit`. A new setting goes in the step that
  uses it, and in `marks`, or the step does not say that it changed.
- Data that were analysed elsewhere have no list of steps until one asks for it (`is_processed` in `steps.rs`). What is
  said of them is `processed` in the engine, which names only what is in the file.
- The view of the plots can be white in a dark window. What is in it is built inside `theme::on_page`, where every colour is
  that of its page. A closure that paints runs later, so it takes its colours along.
- Dark and light change through `turn_to` in `workspace.rs`, which has the plot in front drawn in the new colours before the
  window takes them. So a plot is asked for by `theme::draws_dark`, and everything else goes by `theme::dark`.
- The step that chooses the cells (`cells.rs`) asks the engine for `measures` once for the data and for
  `lost` as a line moves, one question at a time. Both only compare numbers measured before: nothing
  that runs a plan belongs there, or it stops being live.
- The step for the clusters (`clusters.rs`) does run plans, so it asks only while it is open, one at a time:
  `preview` for each resolution, by the code of `cluster`, and `find_again` for each of `_variations`, which are
  the lines of `steps` with one setting changed, only when the user presses for it. Neither keeps anything.
- The page of downstream analyses (`questions.rs`) works out nothing: each question leads to a part of
  the panel or to a plot, or says in `unanswered` what the data lack. List there only what the app can do. A
  new analysis gets a question.
- The methods text is written in `engine/cellview_methods.py` from what was run and what came of it, never from the
  settings in the panel. A new step or setting needs its words there and in its test, and what cannot be known is
  said in `left`. A work it cites is in `WORKS`: check its DOI.
- A subset is opened as a file is, by the file and its id (`at_subset` in `dataset.rs`), so it has a look of its own.
  In the engine it is a folder in `subsets` beside the analysis, with `cells.csv` and all else a file has: `home` is that
  folder, and `root` that of the file, with its lock and copies. `_only_subset` takes the other cells out of `raw`, so
  nothing after it has to know. It starts from the counts, with the settings of what it was made of but for the cutoffs.
- X and `.raw` of a file are two sides (`sides`), where .raw has what X has not. That of .raw is the folder `raw` beside
  the analysis, with all a file has there, its subsets too: `base` is the folder of the side shown, and `root` that of the
  file. Which was shown last is in `side` there. To the window it is a part of the origin (`at_side`), before the subset.
- Several samples are made into one store by `cellview_combine.py`, from the code it writes, which a saved script has
  too. It is in `combined` beside the cache, with `combined.json` on what it was made of, and is opened as any file. The
  table for it is `combining.rs`. Only raw counts are joined.
- Datasets of CELLxGENE are fetched by `cellview_public.py`, and the sheet for them is `public.rs`. One is there whole or not
  at all: everything is done in `cellxgene/.part-<version>`, and moved to `cellxgene/<version>` at the end, with
  `source.json` on where it is from. A partial file is gone on with only under the same ETag.
- What a run of all the steps took is `cost`, kept with it in `analysis.json`. The memory is that of the whole engine, as the
  system counts it from the start of the run (`peak_memory`); Windows has none.
- Two runs are told apart by `_differences`, which has a line for each setting. A new setting needs one, or a run
  with it is taken for the same and the one before is not kept.
- Colours of groups come from `groups()` in the engine, so the panel and plots agree.

### Plots

- A new plot is a `View` in `src/data.rs`, placed in `KINDS`, with an icon of its name in `assets/plots` and `src/icons.rs`, its drawing in `build`
  and its line in `script_plot` in the engine. The list of plots follows from `KINDS`.
- No list of palettes is kept here: `palettes()` in the engine asks ggrust. Names are
  `<scale>:<palette>`, as in `brewer:Set2`. `View::colors` says which kind a plot takes;
  a menu offers only what changes the plot shown.
- A plot that is drawn otherwise than Cellestial does by default gets a row in `deviations.md`.
- What can be changed of a plot (the Adjust panel) is listed in `engine/cellview_options.py`
  and nowhere else: the window draws whatever the engine lists for the plot shown, and
  sends back `tune`. A new option is a line in `options`, and either a name in `ARGUMENTS`
  or a `Call` in `additions`, which makes it in the plot and in the script alike. List
  none that would do nothing: a test changes each and compares the pictures. What belongs
  to a layer goes in `layer_details`: it is listed `under` its switch while that is on.
  Its small tab follows from the title of its section, by `SHELVES`. A switch that shows in the plot
  also has a button over it, by its icon in `OVER` of `viewer.rs`.
- A map in 3D (`depth` in its `tune`) is kept without its angle, which `figure` adds, so that turning it
  is quick. ggrust draws only points in depth, so `options` leaves out what needs a plane.
- What is typed for a plot (`kwargs` and `layers` in its `tune`) becomes `Typed` in
  `cellview_options.py`: a value in the window, itself in the script. `sound` leaves out what does
  not work and says why, so draw through it. Names it may use are in `vocabulary`.
- What the bar of ⌘L lists is `catalogue`, made from the names and docstrings of ggrust and
  Cellestial. `STARTS` has the value a call starts from, between « and », `FIRST` those offered for a
  plot, `UNLISTED` those that work on none. Tests draw each, so a new ggrust shows what changed.
- A grid is a plot whose spec has `panels`, the specs of others. Each plot's cells are in its
  `tune` as `grid_cols` and `grid_rows`, which `panels_of` takes out before it is drawn.
  `View::Grid` is not in `KINDS`, nor is `View::Blank`, an empty cell: the engine says where
  those are (`blanks`), also of a plot that cannot be drawn, and the window puts a button there.
- The layouts a grid can take are `LAYOUTS` in `grid.rs`. They only set those cells and the columns, so
  a layout is never kept itself. Whether the plots keep the shape they have alone is `keep_shape` in the grid's `tune`:
  the window asks for a picture of that size (`shaped`). In one plot with several panels (split, or genes side by side)
  the engine finds the size, by `shaped` there, as only it can measure what is around them. Where each plot is comes from `cells_of_grid`, which measures it
  in the drawing if legends are shared.
- Genes hidden from plots are `hidden` in `Dataset`, kept with the look of the file, and go along with each plot that
  chooses its genes (`picks_genes`). In the engine they are left out after all is ranked, by functions the script has too.
  The kinds suggested are `SELDOM_WANTED`. A new plot that chooses genes has to call `_note_genes`.
- The picture of a whole plot is at most `LARGEST` pixels; beyond that `look_closer` draws
  the part in sight from the op `shapes`. `assets/fonts/LiberationSans` are ggrust's fonts, so
  its text is the same: update them with ggrust.
- The engine notes each plot drawn in `drawn.json` beside the file's analysis; the names
  are those of `drawn_key`.

## Style

- Every module starts with a short comment on what it is for. Comments are plain sentences
  that say why. No em dashes in code, docs or the window.
- Full words for names. Polars over pandas. New engine functions have type hints.
- An error says what was wrong, where, and what to do about it. No `unwrap()` on what came from
  a user, a file or the engine.
- `cargo fmt` for Rust. The Python is not formatted by `ruff`: do not reformat it in passing.

## GPUI

Load the `gpui` skill, if this machine has it, before work on windows, layout, shortcuts, tests or
packaging. New GPUI or platform surprises go there, with the version. Examples online are for a
later GPUI: read the source of 0.2.2 in `~/.cargo/registry/src`.

## Packages

`engine/requirements.txt` is locked for all systems. After changing `requirements.in`:

```sh
uv pip compile engine/requirements.in --universal --python-version 3.12 -o engine/requirements.txt
```

Cytoplex calls genes features since 0.4.0 (`feature_col`, `feature_id`), and Cellestial reads that
since 1.1.1. The window, and the tables it saves, say genes. A store is one `.cpx` file since then;
folders of before are still read (`is_store`).

## Releasing

`scripts/package.sh` makes the disk image, with the `uv` of the PATH in the app: `find_uv` takes that first. The
workflow Release does the same for a tag `v` and the version of `Cargo.toml`, and publishes it with that version's
part of `CHANGELOG.md`. Started by hand it publishes nothing. Tag only when the user says so.
`scripts/install.sh` is run from `main` by those who install with curl, so a push changes it for all at once. It goes
by the name of the disk image. Try it with `CELLVIEW_APP_DIR=<folder>`.

## Testing

Set up once, then run the checks before each commit:

```sh
uv venv --python 3.12 .venv && uv pip install --python .venv -r engine/requirements.txt
```

```sh
cargo fmt --check && cargo clippy --all-targets --locked -- -D warnings
CELLVIEW_PYTHON=$PWD/.venv/bin/python cargo test --locked
grep -o 'def test_[a-z0-9_]*' engine/test_engine.py | sed 's/def /TestEngine./' |
  awk '{g[NR%5]=g[NR%5]" "$0} END{for(i in g)print g[i]}' |
  xargs -P 5 -L 1 .venv/bin/python engine/test_engine.py
```

The last runs every engine test in five processes, in a third of the time that
`.venv/bin/python engine/test_engine.py` takes. So a test there must not depend on another.
While working, run only what the change touches: `cargo test <name>`, `test_engine.py -k <name>`.

Without `CELLVIEW_PYTHON` the tests that need the engine are skipped; CI sets
`CELLVIEW_NEED_ENGINE`, which makes that a failure.

Look at the window too. A debug build opens a menu for a screenshot with
`CELLVIEW_SHOW=save` (or `cells`, `clusters`, `questions`, `subset`, `subsets`, `combine:<folder>`, `combine:<folder>!`, `cellxgene:<words>`, `cellxgene:<words>!`, `methods`, `notebook`, `compare`, `flavor`, `by`, `grid`, `hover`, `code`, `plan`, `data`, `run`, `find:cd3`, `adjust:Labels`, `adding:line`, `adding:line!`, `genes`, `add`, `empty`, `layout`, `pick`, `full`, `doublets`, `batch`, `test`, `tissues`, `scores`, `split`, `trajectory`, `active`, `export`, `plot`, `types:Immune_All_Low`, `zoom:8`, `panel:1`; all are in
`show_off`), and `HOME=<empty folder>` runs it as a new user has it. That installs the engine's
packages again unless `CELLVIEW_PYTHON` is set. Capture only its window, brought to the front first:
a covered one stops repainting. `python assets/logo.py` draws the icons.
