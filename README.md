<div align="center">

<img src="assets/icon.png" alt="" width="112">

# cellview

**Single-cell analysis you can see.**<br>
From raw counts to figures, in one window. No code needed.

[![Release](https://img.shields.io/github/v/release/datavil/cellview?style=flat-square&color=2f6fe8&label=release)](https://github.com/datavil/cellview/releases/latest)
[![macOS](https://img.shields.io/badge/macOS_12+-Apple_silicon-1c1c1b?style=flat-square&logo=apple)](#install)
[![CI](https://img.shields.io/github/actions/workflow/status/datavil/cellview/ci.yml?branch=main&style=flat-square&label=tests)](https://github.com/datavil/cellview/actions/workflows/ci.yml)
[![MIT](https://img.shields.io/badge/license-MIT-00a087?style=flat-square)](LICENSE)

[Install](#install) · [Analyse](#analyse) · [Explore](#explore) · [Plot](#plot) · [Publish](#publish) · [Guide](docs/guide.md)

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/window-dark.webp"><img src="docs/pictures/window-light.webp" alt="cellview with a map of 57,530 cells of pancreatic cancer, coloured by cell type" width="100%"></picture>

<sub>57,530 cells from 35 people, analysed in 13 seconds on an M4 Pro.</sub>

</div>

## Install

```sh
curl -LsSf https://raw.githubusercontent.com/datavil/cellview/main/scripts/install.sh | sh
```

Run it again to update. Then drop a file on the window: `h5ad` `10x` `zarr` `cpx`

## Analyse

<table>
<tr>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/filtering-dark.webp"><img src="docs/pictures/filtering-light.webp" alt="Histograms with cutoffs to drag, and the cells they remove in red" width="100%"></picture>
<br><b>Drag a cutoff</b><br><sub>See which cells go before they go</sub>
</td>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/clusters-dark.webp"><img src="docs/pictures/clusters-light.webp" alt="The same map at five resolutions, with the stability of each cluster" width="100%"></picture>
<br><b>Pick a resolution</b><br><sub>Five side by side, with how stable each cluster is</sub>
</td>
</tr>
</table>

<table>
<tr>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/compare-dark.webp"><img src="docs/pictures/compare-light.webp" alt="Two runs side by side, with the cells that changed cluster" width="100%"></picture>
<br><b>Compare two runs</b><br><sub>Here with and without batch correction</sub>
</td>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/downstream-dark.webp"><img src="docs/pictures/downstream-light.webp" alt="Cards for marker genes, cell types, differential expression and more" width="100%"></picture>
<br><b>Go further</b><br><sub>What can follow the clusters</sub>
</td>
</tr>
</table>

## Explore

<div align="center">

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/big-dark.webp"><img src="docs/pictures/big-light.webp" alt="A map of 200,000 blood cells" width="100%"></picture>

<sub><b>200,000 cells</b> in one window.</sub>

</div>

<table>
<tr>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/embryo-dark.webp"><img src="docs/pictures/embryo-light.webp" alt="A section of a mouse embryo, coloured by cell type" width="100%"></picture>
<br><b>Tissue</b><br><sub>Cells where they were</sub>
</td>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/turning-dark.webp"><img src="docs/pictures/turning-light.webp" alt="A map in 3D that turns" width="100%"></picture>
<br><b>3D</b><br><sub>Drag to turn</sub>
</td>
</tr>
</table>

<table>
<tr>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/velocity-dark.webp"><img src="docs/pictures/velocity-light.webp" alt="RNA velocity as streamlines over a map of the developing pancreas" width="100%"></picture>
<br><b>RNA velocity</b><br><sub>Where cells are heading</sub>
</td>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/order-dark.webp"><img src="docs/pictures/order-light.webp" alt="The same cells coloured by pseudotime" width="100%"></picture>
<br><b>Trajectory</b><br><sub>Cells in order, from the root you choose</sub>
</td>
</tr>
</table>

<table>
<tr>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/conditions-dark.webp"><img src="docs/pictures/conditions-light.webp" alt="A volcano plot of tumour against normal fibroblasts" width="100%"></picture>
<br><b>Tumour against normal</b><br><sub>DESeq2, by patient and not by cell</sub>
</td>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/subsets-dark.webp"><img src="docs/pictures/subsets-light.webp" alt="The menu of subsets under the name of the file" width="100%"></picture>
<br><b>Subsets</b><br><sub>All steps again, on some cells only</sub>
</td>
</tr>
</table>

## Plot

<div align="center">

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/plots-dark.webp"><img src="docs/pictures/plots-light.webp" alt="Sixteen kinds of plots, from UMAP to volcano" width="100%"></picture>

<sub><b>24 kinds of plots</b>, every one adjustable, in the palettes of the journals.</sub>

</div>

## Publish

<div align="center">

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/grid-dark.webp"><img src="docs/pictures/grid-light.webp" alt="A figure of six plots with letters" width="100%"></picture>

<sub><b>Whole figures</b>, lettered and laid out. Export as PNG, JPEG, TIFF, SVG, PDF or HTML.</sub>

</div>

<table>
<tr>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/methods-dark.webp"><img src="docs/pictures/methods-light.webp" alt="The methods section cellview wrote" width="100%"></picture>
<br><b>Your methods section</b><br><sub>Written from what was run, with references</sub>
</td>
<td width="50%" align="center">
<picture><source media="(prefers-color-scheme: dark)" srcset="docs/pictures/code-dark.webp"><img src="docs/pictures/code-light.webp" alt="The Python code of the analysis" width="100%"></picture>
<br><b>Your code</b><br><sub>A Python script that runs without cellview</sub>
</td>
</tr>
</table>

> [!NOTE]
> Your files are never changed, and your data stay on your computer.

## More

<details>
<summary><b>Keys</b></summary>
<br>

| | |
|---|---|
| <kbd>⌘O</kbd> <kbd>⌘N</kbd> | open a file in this window, new window |
| <kbd>⌘T</kbd> <kbd>⌘W</kbd> | new tab for plots, close it |
| <kbd>⌘1</kbd>, <kbd>⌘2</kbd> to <kbd>⌘8</kbd>, <kbd>⌘9</kbd> | the analysis, the tabs after it, the last tab |
| <kbd>⌘F</kbd> | search genes and columns (`Ctrl F` works on a Mac too) |
| <kbd>⌘L</kbd> | add a layer, a scale or a theme to the plot |
| <kbd>⌘R</kbd> | run the analysis |
| <kbd>⌘S</kbd> <kbd>⇧⌘S</kbd> | export the plot, save the data |
| <kbd>⇧⌘C</kbd> | copy the plot |
| <kbd>⌥⌘1</kbd> to <kbd>⌥⌘9</kbd>, <kbd>⌥⌘0</kbd> | map, violin, dots, heatmap, matrix, stacked, volcano, markers, quality; add a plot |
| <kbd>⌘0</kbd> <kbd>⌘=</kbd> <kbd>⌘-</kbd> | reset the view, zoom in, zoom out |
| <kbd>⇧⌘D</kbd> <kbd>⇧⌘L</kbd> | dark or light, show or hide the left panel |
| <kbd>⇧⌘A</kbd> | show or hide the panel that adjusts the plot |
| <kbd>⌘G</kbd> | add a plot beside the one shown |

</details>

<details>
<summary><b>Install by hand, or remove</b></summary>
<br>

Needs a Mac with Apple silicon, macOS 12 or later, and about 1 GB of room.

1. Download the `.dmg` from the [latest release](https://github.com/datavil/cellview/releases/latest) and drag cellview to Applications.
2. Open it. macOS cannot check the app, as it is not notarized by Apple yet. If you trust it, go to
   System Settings, Privacy & Security, and press **Open Anyway**. The line above skips this step.

The first file takes a few minutes to open, while Python and its packages are downloaded to `~/.cellview`.

To remove cellview, delete the app and `~/.cellview`, which has your analyses too. Unless you use `uv`
yourself, `~/.local/share/uv` and `~/.cache/uv` can go as well.

</details>

<details>
<summary><b>Build it yourself</b></summary>
<br>

Needs Rust, Xcode and [`uv`](https://docs.astral.sh/uv/). Linux and Windows are planned.

```sh
cargo run --release -- cells.h5ad
```

`scripts/package.sh` makes the disk image.

</details>

<details>
<summary><b>Data in the pictures, and credits</b></summary>
<br>

| | |
|---|---|
| Pancreatic cancer, cell types by its authors | Peng et al. 2019, [doi:10.1038/s41422-019-0195-y](https://doi.org/10.1038/s41422-019-0195-y) |
| Blood, 200,000 cells | Human PBMC Glaucoma Atlas, [CELLxGENE](https://cellxgene.cziscience.com/collections/de2cde16-c8d3-4a6d-80be-1be9e879aaca) |
| Mouse embryo | Lohoff et al. 2022, [doi:10.1038/s41587-021-01006-2](https://doi.org/10.1038/s41587-021-01006-2) |
| Developing pancreas | Bastidas-Ponce et al. 2019, [doi:10.1242/dev.173849](https://doi.org/10.1242/dev.173849) |
| Bone marrow | NeurIPS 2021 benchmark, [GSE194122](https://www.ncbi.nlm.nih.gov/geo/query/acc.cgi?acc=GSE194122) |

The samples to download in the app come from
[Cellucid's collection](https://github.com/theislab/cellucid-datasets), under the terms of the studies named
beside them. PROGENy is under Apache 2.0, CollecTRI under CC BY 4.0.

</details>

<div align="center">
<br>

Analysis by [Cytoplex](https://pypi.org/project/cytoplex/) · Plots by [Cellestial](https://pypi.org/project/cellestial/) · Window by [GPUI](https://www.gpui.rs)

</div>
