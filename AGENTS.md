# Working on cellview

A GPUI window (`gpui` 0.2.2) over one long-lived Python process. The look follows profold.

- `engine/cellview_engine.py`: everything about the data. One JSON request a line on stdin,
  answers on stdout; the protocol is at the head of the file. Embedded in the binary and
  written to `~/.cellview/engine` when it runs.
- `src/engine.rs`: installs and starts that process, and hands its answers to who asked.
- `src/data.rs`: what the engine says and is asked, without any UI.
- `src/shapes.rs`: draws any part of a plot's SVG at any size, for looking closely.
- `src/ui/dataset.rs`: what a window is about: its file, analysis and settings, shared by its tabs.
- `src/ui/viewer.rs`: a tab, a view of that dataset. `viewer/grid.rs`: the tabs over the view and the grid.
  `viewer/closer.rs`: the sharp part of a magnified plot. `src/ui/workspace.rs`: the tab bar, keys, menus, UI tests.
- `src/ui/parts.rs`: pills, menus, cards. `src/theme.rs`: every colour.

## Rules

- Everything works on macOS, Windows and Linux.
- Never change a file the user opened. Results go in the cache folder.
- A window has one `Dataset`. Whatever changes the data goes through it; a `Viewer` only copies
  what is known, in `follow`, and must never set those fields itself.
- An engine answer can be late: `ask` drops those about a file no longer open. Compare
  again when an answer depends on anything else that can change meanwhile.
- `keep_up` runs every frame and asks for the plot as it should be now, one at a time. To
  change a plot, change the state and notify; do not ask for it.
- Colours of groups come from `groups()` in the engine, so the panel and plots agree.

- A new plot is a `View` in `src/data.rs`, placed in `KINDS`, with its drawing in `build`
  and its line in `script_plot` in the engine. The list of plots follows from `KINDS`.
- No list of palettes is kept here: `palettes()` in the engine asks ggrust. Names are
  `<scale>:<palette>`, as in `brewer:Set2`. `View::colors` says which kind a plot takes;
  a menu offers only what changes the plot shown.
- What can be changed of a plot (the Adjust panel) is listed in `engine/cellview_options.py`
  and nowhere else: the window draws whatever the engine lists for the plot shown, and
  sends back `tune`. A new option is a line in `options`, and either a name in `ARGUMENTS`
  or a `Call` in `additions`, which makes it in the plot and in the script alike. List
  none that would do nothing: a test changes each and compares the pictures. What belongs
  to a layer goes in `layer_details`: it is listed `under` its switch while that is on.
- A grid is a plot whose spec has `panels`, the specs of others. Each plot's cells are in its
  `tune` as `grid_cols` and `grid_rows`, which `panels_of` takes out before it is drawn.
  `View::Grid` is not in `KINDS`.
- The picture of a whole plot is at most `LARGEST` pixels; beyond that `look_closer` draws
  the part in sight from the op `shapes`. `assets/fonts/LiberationSans` are ggrust's fonts, so
  its text is the same: update them with ggrust.
- The engine notes each plot drawn in `drawn.json` beside the file's analysis; the names
  are those of `drawn_key`.

## Packages

`engine/requirements.txt` is locked for all systems. After changing `requirements.in`:

```sh
uv pip compile engine/requirements.in --universal --python-version 3.12 -o engine/requirements.txt
```

Cytoplex's repository has renamed genes to features (`gene_col` is `feature_col`, `gene_id`
is `feature_id`) since the published 0.3.0. Cellestial 1.1.0 and this engine use the old
names. Move all three together.

## Testing

```sh
uv venv --python 3.12 .venv && uv pip install --python .venv -r engine/requirements.txt
.venv/bin/python engine/test_engine.py
CELLVIEW_PYTHON=$PWD/.venv/bin/python cargo test
```

Without `CELLVIEW_PYTHON` the tests that need the engine are skipped; CI sets
`CELLVIEW_NEED_ENGINE`, which makes that a failure.

Look at the window too. A debug build opens a menu for a screenshot with
`CELLVIEW_SHOW=save` (or `by`, `hover`, `find:cd3`, `genes`, `add`, `zoom:8`, `panel:1`), and `HOME=<empty folder>` runs it as a
new user has it. `python assets/logo.py` draws the icons.
