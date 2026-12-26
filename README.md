# cellview

Single-cell analysis in a desktop window, for macOS; Windows and Linux are planned, but not
ready yet. The analysis is [Cytoplex](https://pypi.org/project/cytoplex/)'s, the plots are
[Cellestial](https://pypi.org/project/cellestial/)'s, and the window is drawn with
[GPUI](https://www.gpui.rs).

![cellview showing a UMAP of PBMC 3k](docs/window.png)

## What it does

- **Opens** h5ad, 10x (h5 or matrix folder), zarr and cpx: by dialog, by path, or dropped
  on the window. Of a 10x file with surface proteins or peaks, the genes are read. A tissue
  section (`spatial`) is drawn as in its picture, the right way up and to scale. A sample,
  PBMC 3k, is built in. Four more are downloaded when first opened (7 to 37 MB): the pancreas
  with RNA velocities, a brain section, blood with and without interferon, and PBMC 10k.
- **One window, one dataset.** Tabs are views of it, each with its own plot, genes, settings
  and grid; the analysis, the cutoffs and the names of groups are the same in all. Opening
  another file replaces the data for every tab; `⌘N` opens a window for a second one.
- **Quality control** with cutoffs drawn on the plots, a live count of the cells that
  pass, and cutoffs suggested from the data. Doublets are looked for with Scrublet if you
  give the share expected: in all cells together or within each sample, to be marked or removed.
- **Analysis** in one press: normalisation, variable genes, PCA, neighbours, UMAP and
  Leiden clusters. The clusters can be found again at another resolution without the rest.
  Samples can be corrected for with Harmony: choose the column that names them. That moves
  the map and the clusters, and leaves the values of the genes as they are.
  Under “More”: variable genes as Seurat, Cell Ranger or Seurat v3 find them, and neighbours
  by Euclidean or cosine distance, to match an analysis made elsewhere.
  The Cytoplex code is shown while it runs, and “Code” under the settings has it before.
- **Plots**, in tabs over the view by what they are for: dimensional reduction (UMAP, PCA,
  density, genes side by side, co-expression, elbow), distribution (violin, box, ridge,
  histogram, stacked violins, group sizes), expression by group (dot plot, heatmap,
  matrix, tracks), differential expression (volcano, of a group
  against the rest or against another; marker genes) and quality control.
  Those already drawn of a file are bold, the rest pale. Point at a
  mark (a point, bar, box or tile) to read it beside its colour, scroll to zoom: in to 12×,
  where the part in sight stays sharp, and out to half its size.
- **Marker genes** by Wilcoxon's test or the t-test, chosen over the groups. The list, the
  plots of markers, the volcano plot, the tables and the script all go by the one chosen.
- **Grids** of any of these together, up to sixteen: press “Add to grid” under a plot, or
  add them in the Grid tab. Each takes as many columns and rows as you give it and keeps
  its own settings; the whole has letters, a title, gaps and shared legends.
- **Genes** are suggested most variable first: in the panel, when the search is
  opened with `⌘F`, and among the names that match what is typed.
- **Colours** are ggrust's palettes, all of them: for groups the journals' (ggsci),
  ColorBrewer's and its own; for numbers ColorBrewer's and the viridis family. The menu
  under a plot has those that plot can take. Press a group to light it up on the map.
- **Adjust** any plot in the panel at the right: its layers (points, boxes, contours, trend,
  tests, reference lines), the values it reads, its scales and limits, labels and theme.
  Every layer has settings of its own under it, such as the colour, size and shape of the
  mean, or the width of a box. Only what works for the plot shown is listed, and the exported script has it too.
- **Type the rest.** Under “Code” in that panel, write any argument of the plot
  (`size=2, alpha=0.4`) and any layer of ggrust or Cellestial to add to it, such as
  `stream()` for the RNA velocities in a file, or `geom_rug() + theme_bw()`. A slip leaves the
  plot as it was and says what is wrong.
- **Marker genes** of each group; press one to see it on the cells. Double-click a
  cluster to name it.
- **Saves** the plot (PNG, SVG, PDF), the data (h5ad, cpx), the markers (CSV), and the
  whole analysis as a Python script that runs without cellview.

The files you open are never changed. Analyses are kept under `~/.cellview/cache` and come
back when a file is opened again; one not opened for 60 days is dropped.

## Running it

```sh
cargo run --release
cargo run --release -- cells.h5ad more.h5ad   # a window for each
```

[`uv`](https://docs.astral.sh/uv/) has to be installed. The first time a file is opened,
cellview uses it to put Python, Cytoplex and Cellestial into `~/.cellview/engine` (about
600 MB). This needs the network; after it, only the
samples to download do.

## Keys

`Ctrl` stands for `⌘` off a Mac.

| | |
|---|---|
| `⌘O` `⌘N` | open a file in this window, new window |
| `⌘T` `⌘W` | another view of the data, close it |
| `⌘F` | search genes and columns (`Ctrl F` works on a Mac too) |
| `⌘R` | run the analysis |
| `⌘S` `⇧⌘S` | save the plot, save the data |
| `⌥⌘1` to `⌥⌘9`, `⌥⌘0` | embedding, violin, dots, heatmap, matrix, stacked, volcano, markers, quality; the grid |
| `⌘0` `⌘=` `⌘-` | reset the view, zoom in, zoom out |
| `⇧⌘D` `⇧⌘L` | dark or light, panel under or beside |
| `⇧⌘A` | show or hide the panel that adjusts the plot |
| `⌘G` | add the plot to the grid |

MIT licensed. The samples to download are not part of cellview: they come from
[Cellucid's collection](https://github.com/theislab/cellucid-datasets), and are under the terms
of the studies named beside them.
