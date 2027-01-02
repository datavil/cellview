# Guide to cellview

Everything cellview does, in words. For pictures, see the [README](../README.md).

- **Opens** h5ad, 10x (h5 or matrix folder), zarr and cpx: by dialog, by path, dropped
  on the window, or from Finder by a double-click (not zarr, which is a folder). Of a 10x file with surface proteins or peaks, the genes are read. A tissue
  section (`spatial`) is drawn as in its picture, the right way up and to scale, with the microscope image
  behind the cells if the file has one. Tissue image, over the plot and in the panel, turns it off. With several
  sections in one file there is no image, as the file does not say which cells are from which. A sample,
  PBMC 3k, is built in. Four more are downloaded when first opened (7 to 37 MB): the pancreas
  with RNA velocities, a brain section, blood with and without interferon, and PBMC 10k.
- **Combines samples.** Choose or drop several files, or press Open and Combine samples, and a table comes up with a
  line for each: the name of its sample, any columns you add, such as week, donor or treatment, and its cells. What
  the names of the files tell is filled in, for you to check. Combine makes one dataset of their raw counts, with
  the genes they all have, and opens it; the files are not changed, and it is kept in `~/.cellview/combined`. In
  unfiltered 10x files, barcodes with fewer than 200 genes are left out as empty droplets, and the table says how
  many. Batch correction is off until you choose a column for it, such as `sample`.
- **Searches CELLxGENE.** Press Open and Search CELLxGENE, or CELLxGENE in the panel of an empty window, and type any
  words: tissue, disease, species, method, title or paper. Each dataset is listed with its cells and the size of its
  file. Download fetches the one chosen, checks it, converts it to cpx, which opens faster and is mostly smaller, and
  opens it. The window waits meanwhile, and others can be used. A download that was stopped or cut off can be resumed or
  deleted, and nothing is opened that is not whole. It needs twice the size of the file on the disk until it is
  converted. One with RNA velocities stays an h5ad, as those belong to the map it came with. The methods text names the
  dataset and cites its paper, and the saved script downloads the same version. The list is fetched again once a day, which can take
  half a minute, and the one from before does meanwhile and without a connection. Datasets are kept in `~/.cellview/cellxgene`: one not opened for 60 days is
  deleted, but never one you analysed, and a download that was given up goes after 7 days.
- **Names the file beside the logo**, with its cells and genes. The pointer on a number says how many
  there were before filtering, and on the name where the file is.
- **Says what it took for what.** Raw counts and logarithms are told from the numbers, not from
  the names of layers. Where that is not certain, or a layer such as `spliced` had to do for the
  counts, a note says so. Unspliced and ambiguous counts are never taken for the counts. Counts or
  log values kept in `.raw` are read if the genes are the same. Where X is scaled, as a processed
  scanpy file has it, all genes of `.raw` are shown in its place, with the maps, clusters and columns
  of the cells, and a note says what is left out.
- **X or .raw**: a file opens on X. If its `.raw` has something else, such as the counts of all genes, press `.raw`
  under the name of the file to work on that, and X to go back. Each has its own analysis, names, subsets and plots, so
  neither changes the other, and the file opens again on the one you had last. The pointer on either says how many genes
  it has and what its values are. The saved script and the methods say which was used.
- **One window, one dataset.** The Analysis tab is always there, before the plots, with the cutoffs, the steps
  and the plots they are judged by. The tabs after it are for plots, each with its own genes,
  settings and grid; the one in front has its name, the others an icon. The analysis, the cutoffs and the names of groups are the same in all. Opening
  another file replaces the data for every tab; `⌘N` opens a window for a second one.
  A file is open in one window at a time: opened again, that window comes to the front.
- **The steps of the analysis** are a list at the left of the Analysis tab: filtering, doublet detection, feature
  selection, dimensionality reduction, neighbours and UMAP, and clustering. Each says how it is set or what came of
  it, and is ticked once it was run. Press one for its settings and for what they are judged by. Change one, and it is
  marked with those after it that will be run again. The plots are apart from them, as icons at the left of the view, and are adjusted at the right as any other. A faded t-SNE is made when you press it. What was done can be read from the icons at the right of the view: the code, the plan, the data, the methods in words and what the last run changed.
- **Data that are processed already** have no steps to do. If a file comes with a map (UMAP, t-SNE or PCA) and with
  clusters, cell types or a graph of neighbours, the list is replaced by “Already processed” and what was found in the
  file, and you can go on with Downstream analysis. “Process again…” shows the steps, for an analysis of your own.
- **What a button does** is said while the pointer rests on it, and so is what each setting changes.
- **Filtering** is about which cells to keep, and where a file without a map
  opens. The cutoffs for genes and mitochondrial RNA are lines to drag over what they cut. While you do, the
  cells that would go are counted by reason and shown in red on the map, or by their counts and genes before there
  is one. Dragged to the end, a cutoff is off. Nothing is run for this until you run the analysis.
- **Quality control** with cutoffs drawn on the plots, a live count of the cells that
  pass, and cutoffs suggested from the data. Doublets are looked for with Scrublet if you
  give the share expected: in all cells together or within each sample, to be marked or removed.
- **Analysis** in one press: normalisation, variable genes, PCA, neighbours, UMAP and
  Leiden clusters. The clusters can be found again at another resolution without the rest.
- **How finely to split the cells** is shown by the step “Clustering”, once the analysis was run.
  It shows the map at five resolutions side by side, each with the clusters you would get. Press one to see it
  large, and use it if you like it. “Check stability” finds the clusters in use anew with fewer and more
  variable genes, components and neighbours and at resolutions nearby, one change at a time. It then says how much
  of each cluster stayed the same (the cells in both, of all in either): firm from 85%, loose below 60%, in the middle
  of all that was tried. It also says which clusters become one, and with which settings. Your analysis stays as it is.
  Samples can be corrected for with Harmony: choose the column that names them. That moves
  the map and the clusters, and leaves the values of the genes as they are.
  Numbers that name clusters or samples, as in `seurat_clusters`, are read as groups.
  “Undo analysis” shows the data as they were, and “Redo analysis” brings it back, with the
  names, drawn groups, scores and splits. The analysis is kept for it until you run another.
  Variable genes as Seurat, Cell Ranger or Seurat v3 find them, and neighbours
  by Euclidean or cosine distance, to match an analysis made elsewhere. “Reset” puts all settings back, once you changed any.
  The Cytoplex code is under “Code” at the right of the Analysis tab, and shown while it runs. “Notebook” has the same code in cells, one for each step. “Plan” says how Cytoplex would run it, and “Data” draws what the data are made of.
- **Methods**, at the right of the Analysis tab: what the analysis shown did, in words for a paper, with its cutoffs,
  how many cells and genes were left, the settings of each step, what was made since (splits, scores, trajectory, activity)
  and the works to cite. It goes by what was run and not by settings changed since, and lists what only you can add.
- **Analyse subset**, under the groups: all steps again on the cells of some groups only, from their
  counts. The line under the name of the file turns to another subset or back to all cells, and each
  keeps its own steps, names and plots. A subset can have subsets.
- **What it took**: the time of the last full run and the most memory it had, under “Analysis done”. The button to run again is back once you change
  a setting, and ⌘R runs all steps at any time.
- **Compare**, below “Methods” once you ran the analysis again with another setting: the two runs side by side, what was
  set otherwise, how many cells changed cluster and where the cells of each cluster were. “Restore previous run”
  swaps them, with the names, groups and scores each had. The last two runs are kept, which takes room on the disk for
  both; “Delete previous run” frees it.
- **Downstream analysis**, under the steps in the Analysis tab, lists what can follow the clusters: what sets each group apart, which cell types they are,
  which cells come first, what is active in each group, which genes change between conditions, and whether
  groups differ in size between samples. Each leads to what answers it, or says what your data lack for it.
- **Trajectory**, under “Downstream analysis” in the Analysis tab: choose the group the others come from,
  such as the stem cells, and the cells are put in order from there by diffusion pseudotime, as scanpy's
  `dpt` does it, starting at the cell in the middle of that group. The groups are listed in that order,
  each with the earlier one it is most connected to by PAGA. The order is a column, `dpt_pseudotime`, for
  every plot, what is saved and the script. The data do not say where it begins, and every connected group
  gets a place, also one that has nothing to do with the others. Another analysis takes the order away.
- **Pathways and regulators**, also under “Downstream analysis”: which of 14 pathways, or of some 600
  transcription factors, are more active in a group than in the other cells, told by the genes they change.
  Press one to colour the cells by it; it is then a column for every plot, what is saved and the script. The
  values are those of decoupler's `ulm`, with the genes of
  [PROGENy](https://github.com/saezlab/progeny) (human and mouse) and
  [CollecTRI](https://zenodo.org/records/8192729) (human only). Each table is downloaded (3 to 4 MB) only if
  you agree. Beside a regulator is the share of the group's cells its own gene is seen in, as regulators
  share genes and some are listed for the work of another.
- **Plots**, chosen from “Add a plot” in the middle of a new tab, by what they are for: dimensional reduction (UMAP, t-SNE, PCA,
  density, genes side by side, co-expression, elbow), distribution (violin, box, ridge,
  histogram, stacked violins, group sizes, shares of samples), expression by group (dot plot, heatmap,
  matrix, tracks, gene against gene), differential expression (volcano, of a group
  against the rest or against another; marker genes) and quality control (also the variable genes the
  analysis chose, against their mean).
  The two panes under a plot add another next to it, and “Change the plot” in the menu of
  a right-click puts another in its place. Point at a
  mark (a point, bar, box or tile) to read it beside its colour, scroll to zoom: in to 12×,
  where the part in sight stays sharp, and out to half its size.
- **Marker genes** by Wilcoxon's test or the t-test, chosen over the groups. The list, the
  plots of markers, the volcano plot, the tables and the script all go by the one chosen. Wilcoxon's test is
  corrected for ties, and fold changes are those of the mean expression, both as in Seurat.
- **Pages**: whatever a map was coloured by stays a page of it. The dots under the plot stand
  for them, and the arrows, or `←` and `→`, turn from one to the next. The cells stay in place from page to page. A volcano plot has a
  page for each group.
- **t-SNE** is not part of the analysis, as it can take longer than all the rest. It is computed from the same
  components the first time you open it, kept with the analysis, and written into the script and the methods.
- **3D**: a map of three components or more, such as a 3D UMAP in the file or the PCA, is drawn in depth by
  the cube over it. Drag to turn it, and double-click to go back. Names, contours and what is
  said of a cell under the pointer are only on a flat map.
- **Shares of samples**: how much of each sample each group is, as bars. The Adjust panel says
  which column holds the samples, and sets their conditions side by side.
- **Suggested cell types**: under Groups, choose the tissue your sample came from, and each cluster
  gets the name most of its cells have by CellTypist's model of that tissue, with their share. Press
  a name to use it. One that half the cells or fewer have is marked with a question mark. There are
  20 models, and those of your species are listed. One is downloaded (0.2 to 8 MB) only if you
  agree, and your data stay on your computer. A model gives cells of another tissue one of its own
  names all the same, so check them against the markers. For spots of a tissue the
  button is grey, as each spot holds several cells.
- **Split a group further**: click a group in the list, such as the T cells, and press **Subcluster**
  below it. Smaller groups are looked for in it alone, and every other group stays as it is. It is
  Leiden on the neighbours the analysis found, as scanpy's `restrict_to` does it. Variable genes and
  neighbours are not looked for anew among those cells. The parts are in a column of their own beside
  the clusters, can be named and split again, and one press undoes a split. A higher resolution makes
  more parts, also of cells that are all alike, so look at the markers before you trust them. New
  clusters or another analysis take the splits of the old ones away.
- **Scores**: paste the genes of a set, such as those of a pathway, and each cell gets a score for
  them, to colour a map by or compare between groups. **Cell cycle** tells the phase of each cell by 97
  genes. Both are what scanpy gives. Where few cells divide, many are given a phase by chance.
- **Tooltips** say what a mark is. Under Labels in the Adjust panel you turn them off, choose
  their lines and decimals, and on a map of cells add any column or gene from a list you can search.
- **Between conditions**: a volcano plot of the genes that change in one group of cells, between
  samples that were treated and not, or the like. The counts of each sample are added up and
  compared by DESeq2, so a sample counts once and not as thousands of cells. It takes two samples
  of each condition or more, better three. Donors that are in both are compared in pairs. What is
  compared is chosen in the Adjust panel, and all genes are saved as a table from Save.
- **Select cells** by drawing around them on a map: press the dashed loop in its corner, or hold `⇧`
  and drag. A card says how many there are and which groups they are from. Kept as a group,
  they are in the column `selection`, for every plot, the markers and what is saved. A script
  saved then has a table beside it, `…-selection.csv`, that says which cells they were.
- **Grids** of any of these together, up to sixteen: press the four panes under a plot
  and pick a layout, such as side by side, 2 × 2 or one large with two small. The plot is the first in it,
  and you fill the other cells. A grid is laid out anew the same way, with its plots kept. “All pages in a
  grid” there puts each page of a map in it at once. An empty tab can start from a layout too.
  Plots next to each other are squeezed to fill the view. The frame beside the four panes gives each the
  proportions it has alone, also in what you export. It is there too for one plot in several panels, such as a
  UMAP split by condition or genes side by side.
  Press a plot to select it: a line goes around it, and its settings are at the right. A press beside the plots selects the whole grid.
  Each plot takes as many columns and rows as you give it and keeps its own settings. One that is taken out leaves its cell for another; the whole has letters, a title, gaps and shared legends.
  The palette is that of all its plots, or of the one chosen at the right alone.
- **Genes** are suggested most variable first: in the panel, when the search is
  opened with `⌘F`, and among the names that match what is typed.
- **Colours** are ggrust's palettes, all of them: for groups the journals' (ggsci),
  ColorBrewer's and its own; for numbers ColorBrewer's and the viridis family. The menu
  under a plot has those that plot can take. Press a group to light it up on the map; on a
  split map every panel stays, also one with none of the group.
- **Adjust** any plot in the panel at the right: its layers (points, boxes, contours, trend,
  tests, reference lines), the values it reads, its scales and limits, labels and theme.
  Every layer has settings of its own under it, such as the colour, size and shape of the
  mean, the width of a box, or the halo around the names on a map. Only what works for the plot shown is listed, and the exported script has it too.
  The quality control plots have their colours there too; the highest expressed genes also take a palette.
  What is on or off, such as the outline of the cells, contours, points or a box, also has an icon over the plot.
  They are on five small tabs, Plot, Scales, Labels, Style and Code; a dot marks those you changed.
- **Hide genes** that say little, under Hidden genes in the Adjust panel of a plot that chooses its genes itself: the
  highest expressed, the plots of markers and the names of a volcano. Mitochondrial and ribosomal genes, MALAT1 and NEAT1
  go by kind, any other gene by a press on its name, and a press brings them back. The next in rank take their
  place, and the line over the plot says how many are hidden. Only plots change: shares stay those of all counts, tests
  and tables keep every gene, and genes you chose are always drawn. It is kept with the file and is in its script.
- **Size.** A plot fills the view, or has the size you give it: drag its lower right corner, or
  type a width and a height in the panel. Saved pictures and the script have that size.
- **Type the rest.** Under “Code” in that panel, write any argument of the plot
  (`size=2, alpha=0.4`) and any layer of ggrust or Cellestial to add to it, such as
  `stream()` for the RNA velocities in a file, or `geom_rug() + theme_bw()`. A slip leaves the
  plot as it was and says what is wrong.
- **Find what to add** with `⌘L`, or the + beside that field: a bar with every layer, statistic,
  scale and theme of ggrust and Cellestial for the plot, by name or by what it does, as `horizontal`.
  Those worth a look for the plot come first. `↵` adds one, after you have changed its value if it
  has one. What was added is listed in the panel, each with a × that takes it away.
- **Marker genes** of each group; press one to see it on the cells. A plot with no place for a gene stays, and the map opens in a tab beside it. Double-click a
  cluster to name it. The names are in a column of their own, `annotation`, and the clusters stay as
  they were found. Those of a second column are in `<column>_annotation`. A file that has a column
  of that name keeps it, and the new names are in `annotation_2`.
- **Copies the plot** with `⇧⌘C`, or from the menu of a right-click on it, to paste into slides or a message.
- **Exports the plot** with `⌘S`, or from the menu of a right-click on it: PNG, JPEG, TIFF, SVG, PDF, an HTML
  page that says what a mark is under the pointer, or, under “Advanced”, a `.ggrs` that ggrust opens again. Set its size in pixels,
  mm, cm or inches, the resolution, light or dark colours, a transparent background and the quality of a JPEG,
  beside a picture of what will be written. Text and points keep their size when the plot gets smaller.
- **Saves** the data (h5ad, cpx), the markers (CSV), and the
  whole analysis as a Python script or a Jupyter notebook that runs without cellview. The notebook has the
  code of the script in cells, one for each step under its name, and no outputs until you run it. A table
  saved beside either, such as the cells you selected, is needed to run it. To read the steps as cells in
  the window, choose Notebook at the right of the analysis.

The files you open are never changed. Close the window whenever you like: at the next start it
is where it was, with its tabs, plots and settings, and every file you open again has those it
was left with. Analyses are kept under `~/.cellview/cache` until you delete them. They go by the
place and the date of the file, so one that is moved or changed has to be analysed again.
