# Changelog

## Unreleased

- **Jupyter notebook**: Save has the whole analysis as a notebook too, with a cell for each step under its name. It is
  the code of the Python script, runs without cellview and ends with the plot. Notebook, at the right of
  the analysis, shows the steps so.
- **Work on .raw**: if a file keeps other genes or values in `.raw`, such as the counts of all genes, press `.raw` under
  its name to analyse those, and X to go back. Each keeps its own analysis.
- **Processed data are taken as they are**: a file that comes with a map and clusters says “Already processed”, and what
  it has, instead of listing every step as still to do. “Process again…” shows the steps.
- **Split maps keep every panel** when a group is lit: one with none of the group shows its cells in grey,
  instead of being left out. The grey of a panel is now that of its own cells only.
- **Files have an icon in Finder**: cpx and h5ad files show cellview's mark on a sheet of paper, clear in a list too. An
  h5ad that another app opens by default can show the icon of that app.
- **The tissue image** is drawn behind the cells of a spatial plot, and in its script. Tissue image, over the plot and
  in the panel, turns it off. Names on cells is no longer offered there.
- **Names on cells**, over a plot, now works also where the names were turned off in the panel: one press brings them
  back.
- **The plot keeps its room** in a smaller window: the left panel, if it was made wider, gives way. Before, with the
  settings of the plot open, it left a strip with the buttons out of reach.
- **Suggest cell types** is grey for spots of a tissue, and says why, instead of failing once a tissue is chosen.
- The spatial plot has its name and an icon of its own.
- **Errors can be copied**: Copy beside one takes its whole text, for a question or a report.
- **CELLxGENE no longer times out**: its server often takes up to half a minute to send the list of datasets, which is
  now waited for. The sheet says so meanwhile, and where no newer list can be had, the button Update tries again.
- **Progress says what is being done**: the step of the analysis by its name in the panel, and how long it has taken.
  Where the work is counted, as in a download, it has a percentage, and the time left once the speed has settled.
  The analysis has no percentage any more: it stood at 97% for most of a run.
- **Hide genes from plots**: mitochondrial and ribosomal genes, MALAT1 and NEAT1, or any gene in the plot, with a press
  under Hidden genes in the Adjust panel. The next genes in rank take their place in the highest expressed, the plots of
  markers and the names of a volcano. Genes you chose stay, and no number of the analysis changes.
- **More to adjust in the quality control plots**: the fill, outline, smoothing, box and quartile lines of cell quality;
  the palette, or one fill, and the boxes and outliers of the highest expressed genes; the two colours of the variable
  genes; the colour, line and numbers of the PCA elbow.
- **Icons at both sides of the analysis**: its plots at the left, and at the right the code, notebook, plan, data, methods
  and comparison, which were in the menu Report. The t-SNE is faded until it is made. The bar under the plot has only
  what belongs to that plot.

## 0.2.0

- **Public data**: press Open and Search CELLxGENE to find a dataset by tissue, disease, species or paper, download it
  and open it. The size is shown first, a download that was stopped can be resumed, and the methods text cites the
  paper.
- **“Analysis done”** stands in place of “Run again” until a setting is changed. ⌘R still runs all steps.
- The title and tabs over the settings of a plot are easier to read.
- Installed or updated with one line in Terminal: see [Install](https://github.com/datavil/cellview#install).
- **Opens files from Finder**: double-click a cpx, h5ad or 10x h5 file, or choose cellview under Open With. A zarr is a
  folder, so drop it on the window as before.
- **Tissue images are kept**: the data saved from an h5ad file with images of the tissue has them too.
- **The numbers of marker genes are other than in 0.1.0**, also for files analysed before. Wilcoxon's test is
  corrected for ties, so its p-values are mostly smaller. The fold change is that of the mean expression, and
  no longer of the mean of its logarithms. Both are as in scanpy 2 and closest to Seurat. The order of the
  genes can change with them. Comes with Cytoplex 0.6.0 and Cellestial 1.1.2.

Not signed with an Apple Developer ID yet, so macOS asks before the first start: see
[Install](https://github.com/datavil/cellview#install).

## 0.1.0

The first version, for Macs with Apple silicon.

- **Files**: opens h5ad, 10x, zarr and cpx, and never changes them. It says which values it took for the
  counts. Every file opens again as it was left.
- **Several samples**: choose or drop more than one file, and a table names each sample and describes it, such as
  by week or donor. They become one dataset, without the empty droplets of unfiltered 10x files.
- **Analysis, step by step**: filtering with cutoffs to drag, doublets (Scrublet), variable genes, PCA, batch
  correction (Harmony), neighbours, UMAP, t-SNE and Leiden clusters, with resolutions side by side and a check
  of how stable the clusters are. Two runs can be compared, and the one before restored.
- **Subsets**: all steps again on some groups only, in the same window.
- **Groups**: named, split further, or drawn around on a map. Cell types are suggested by CellTypist.
- **Downstream analysis**: marker genes, differential expression between conditions (DESeq2), trajectories,
  pathways and regulators (PROGENy, CollecTRI), gene set and cell cycle scores, and cell composition.
- **Plots**: twenty-four kinds, alone or in grids, with maps in 3D, ggrust's palettes, a panel for every setting,
  and layers added by name with ⌘L or typed as Python.
- **To take along**: plots in seven formats, the data, tables, a Python script that runs without cellview, and the
  methods in words for a paper, with the works to cite.
- **The window**: light or dark, with plots that can stay white.

Not signed with an Apple Developer ID yet, so macOS asks before the first start: see
[Install](https://github.com/datavil/cellview#install).
