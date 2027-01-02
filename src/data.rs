//! What the engine says about a dataset, and what it is asked to draw.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// A dataset as it is shown: the file, or the analysis made of it.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Info {
    pub title: String,
    pub path: String,
    /// Whose data they are, where that is known.
    #[serde(default)]
    pub source: Option<String>,
    pub format: String,
    /// Cells shown, and cells in the file.
    pub cells: usize,
    pub cells_read: usize,
    /// All cells of the file, of which a subset has some.
    #[serde(default)]
    pub cells_in_file: usize,
    /// The subset shown, by its id, and all there are of the file, each after what it is of.
    #[serde(default)]
    pub subset: Option<String>,
    #[serde(default)]
    pub subsets: Vec<Subset>,
    /// X and .raw, where the file has both and one can be turned to the other.
    #[serde(default)]
    pub sides: Vec<Side>,
    /// What the file has that an analysis makes, if it was analysed elsewhere.
    #[serde(default)]
    pub processed: Vec<String>,
    /// Genes in the file.
    pub genes_read: usize,
    /// The most variable first, once the engine ranked them.
    pub genes: Vec<String>,
    /// How many of those are highly variable.
    #[serde(default)]
    pub variable: usize,
    pub columns: Vec<Column>,
    pub embeddings: Vec<String>,
    /// What the values the plots read are: counts, log or normalized.
    pub layer_kind: String,
    /// Whether the analysis was made here.
    pub analysed: bool,
    /// What the analysis took. Those of a cellview that did not measure it have none.
    #[serde(default)]
    pub cost: Option<Cost>,
    /// Whether there is an analysis to show again, after going back to the file.
    pub can_bring_back: bool,
    /// Whether the run this one took the place of is kept, to compare them.
    pub can_compare: bool,
    pub has_counts: bool,
    /// The columns of the file that could say which sample a cell is from.
    pub batches: Vec<String>,
    /// How many doublets the analysis found, where it looked for them.
    pub doublets: Option<usize>,
    pub params: Params,
    /// Names given to groups, by the column they are the groups of.
    pub names: BTreeMap<String, BTreeMap<String, String>>,
    /// The column those names are in, by the column they are of. A file can have one of the
    /// name it would have, so only the engine knows it.
    pub named: BTreeMap<String, String>,
    /// The column with the groups of cells that were drawn on a map, if there are any.
    #[serde(default)]
    pub picked: Option<String>,
    /// The columns with groups that were split further.
    pub splits: BTreeMap<String, Split>,
    /// Whether it is known which cells are neighbours.
    pub has_graph: bool,
    pub scores: Vec<Score>,
    /// Whether there are the logarithms scores are made of.
    pub can_score: bool,
    /// What the activity of can be told in the cells.
    pub networks: Vec<Network>,
    /// The pathways and regulators whose activity was made a column.
    pub active: Vec<Active>,
    /// The order the cells were put in, if they were.
    pub trajectory: Option<Trajectory>,
    /// The plots drawn of this file, now or when it was open before, by `drawn_key`.
    pub drawn: Vec<String>,
    pub palettes: Palettes,
    /// The tissues cell types can be suggested for.
    pub tissues: Vec<Tissue>,
    /// Whether a tissue was measured in spots, each with several cells, and not cell by cell.
    pub spots: bool,
    /// The fewest genes of a cell to start from, less where only some were measured.
    pub least_genes: f64,
    pub notes: Vec<String>,
}

/// X or the .raw of a file, each of which has an analysis of its own.
#[derive(Clone, Debug, Deserialize)]
pub struct Side {
    /// As the engine is asked for it.
    pub key: String,
    pub genes: usize,
    /// What its values are, in words.
    pub kind: String,
    pub shown: bool,
}

/// Some of the cells of a file, which have an analysis of their own.
#[derive(Clone, Debug, Deserialize)]
pub struct Subset {
    pub id: String,
    pub name: String,
    /// The subset it was made of, if it was not of all cells, and how many it is under.
    pub of: Option<String>,
    pub depth: usize,
    pub cells: usize,
}

impl Info {
    pub fn shown_subset(&self) -> Option<&Subset> {
        let shown = self.subset.as_ref()?;
        self.subsets.iter().find(|s| s.id == *shown)
    }
}

/// A column in which groups of another were split further.
#[derive(Clone, Debug, Deserialize)]
pub struct Split {
    /// The group each part was split from.
    pub from: BTreeMap<String, String>,
}

/// A table of genes that tell how active pathways or regulators are.
#[derive(Clone, Debug, Deserialize)]
pub struct Network {
    pub key: String,
    pub name: String,
    pub of: String,
    /// How large the download is. None where there is no table for the species.
    pub megabytes: Option<f32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Active {
    pub key: String,
    pub name: String,
    /// None if it cannot be made of the data now, and then why.
    pub column: Option<String>,
    pub why: Option<String>,
}

/// How active something is in a group.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Activity {
    pub name: String,
    /// By how many standard deviations more than in the other cells.
    pub by: f64,
    /// The share of the cells of the group that have its own gene, if that is in the data.
    pub seen: Option<f64>,
}

/// The order of the cells from a group on.
#[derive(Clone, Debug, Deserialize)]
pub struct Trajectory {
    /// The column it is in.
    pub column: String,
    /// The group it starts with, and the column that has it.
    pub group: Option<String>,
    pub by: Option<String>,
    /// The groups, the earliest first.
    pub groups: Vec<Along>,
    /// How many cells have no place in it.
    pub apart: usize,
}

/// Where a group is in the order of the cells.
#[derive(Clone, Debug, Deserialize)]
pub struct Along {
    pub name: String,
    pub at: Option<f64>,
    /// The earlier group it is most connected to, and how much.
    pub after: Option<String>,
    pub link: Option<f64>,
}

/// A set of genes the cells were scored for.
#[derive(Clone, Debug, Deserialize)]
pub struct Score {
    pub name: String,
    /// What was made of it, the one to look at last. None if it cannot be made of the data now.
    pub columns: Vec<String>,
    pub found: usize,
    pub missing: Vec<String>,
    /// Why it cannot be made.
    pub why: Option<String>,
}

/// A model that knows the cell types of a tissue.
#[derive(Clone, Debug, Deserialize)]
pub struct Tissue {
    pub key: String,
    pub name: String,
    /// What the model was made of.
    pub of: String,
    pub types: usize,
    pub megabytes: f32,
}

/// The colours there are to choose from, as the engine has them of ggrust.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Palettes {
    pub groups: Vec<Palette>,
    pub numbers: Vec<Palette>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Palette {
    pub key: String,
    pub name: String,
    /// What it is listed under.
    pub family: String,
    /// A few of its colours, to show it by.
    pub colors: Vec<String>,
}

/// The palette meant by a name in the settings. The first version wrote `magma` for what
/// is `viridis:magma` now, and a palette may be gone; Cellestial's is always there.
pub fn palette_key(list: &[Palette], name: &str) -> String {
    let (after, before) = (format!(":{name}"), format!("{name}:"));
    let is = |test: &dyn Fn(&str) -> bool| list.iter().find(|p| test(&p.key));
    is(&|k| k == name)
        .or_else(|| is(&|k| k.ends_with(&after)))
        .or_else(|| is(&|k| k.starts_with(&before)))
        .map_or("cellestial".into(), |p| p.key.clone())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Groups,
    Numbers,
    Text,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Column {
    pub name: String,
    pub kind: Kind,
    pub groups: Option<usize>,
}

impl Info {
    /// The column whose groups are shown by their names in this one.
    pub fn named_of(&self, column: &str) -> Option<&String> {
        let mut named = self.named.iter();
        named.find(|(_, c)| *c == column).map(|(of, _)| of)
    }

    pub fn kind(&self, column: &str) -> Option<Kind> {
        self.columns
            .iter()
            .find(|c| c.name == column)
            .map(|c| c.kind)
    }

    /// The column that most likely says what the cells are: names given here, then
    /// clusters, then whatever else groups them.
    pub fn best_grouping(&self) -> Option<String> {
        let groups: Vec<&Column> = self
            .columns
            .iter()
            .filter(|c| c.kind == Kind::Groups && c.groups.unwrap_or(0) > 1)
            .collect();
        let known = [
            // As a file has it that was saved here.
            "annotation",
            "cell_type",
            "celltype",
            "cell_types",
            "leiden",
            "louvain",
            "clusters",
            "cluster",
        ];
        let given = ["leiden"]
            .into_iter()
            .filter_map(|c| self.named.get(c))
            .chain(self.named.values())
            .map(String::as_str);
        given
            .chain(known)
            .find_map(|k| groups.iter().find(|c| c.name.eq_ignore_ascii_case(k)))
            .or_else(|| groups.first())
            .map(|c| c.name.clone())
    }
}

/// The settings of the analysis, under the names Cytoplex gives them.
/// An analysis kept from before a setting came to be has the usual value of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Params {
    pub min_genes: Option<f64>,
    pub max_genes: Option<f64>,
    pub max_mito: Option<f64>,
    pub min_cells: Option<f64>,
    /// The share of doublets expected, in percent. Nothing looks for none.
    pub doublets: Option<f64>,
    pub remove_doublets: bool,
    /// The column whose groups are each searched for doublets alone.
    pub doublet_batch: Option<String>,
    pub n_top_genes: f64,
    /// How variable genes are found, among `FLAVORS`.
    pub flavor: String,
    pub n_components: f64,
    /// The column whose groups are batches to correct for.
    pub batch: Option<String>,
    pub n_neighbors: f64,
    /// How far apart two cells are, among `METRICS`.
    pub metric: String,
    pub min_dist: f64,
    pub resolution: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            min_genes: Some(200.),
            max_genes: None,
            max_mito: None,
            min_cells: Some(3.),
            doublets: None,
            remove_doublets: false,
            doublet_batch: None,
            n_top_genes: 2000.,
            flavor: FLAVORS[0].0.into(),
            n_components: 50.,
            batch: None,
            n_neighbors: 15.,
            metric: METRICS[0].0.into(),
            min_dist: 0.5,
            resolution: 1.,
        }
    }
}

/// The ways to find variable genes, by Cytoplex's names. The last needs raw counts.
pub const FLAVORS: [(&str, &str); 3] = [
    ("seurat", "Seurat"),
    ("cell_ranger", "Cell Ranger"),
    ("seurat_v3", "Seurat v3"),
];

/// The distances neighbours can be found by.
pub const METRICS: [(&str, &str); 2] = [("euclidean", "Euclidean"), ("cosine", "Cosine")];

/// One setting of the analysis, as a row of the panel changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    MinGenes,
    MaxGenes,
    MaxMito,
    MinCells,
    Doublets,
    TopGenes,
    Components,
    Neighbors,
    MinDist,
    Resolution,
}

impl Knob {
    pub const CUTOFFS: [Knob; 4] = [
        Knob::MinGenes,
        Knob::MaxGenes,
        Knob::MaxMito,
        Knob::MinCells,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Knob::MinGenes => "min-genes",
            Knob::MaxGenes => "max-genes",
            Knob::MaxMito => "max-mito",
            Knob::MinCells => "min-cells",
            Knob::Doublets => "doublets",
            Knob::TopGenes => "top-genes",
            Knob::Components => "components",
            Knob::Neighbors => "neighbors",
            Knob::MinDist => "min-dist",
            Knob::Resolution => "resolution",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Knob::MinGenes => "Fewest genes in a cell",
            Knob::MaxGenes => "Most genes in a cell",
            Knob::MaxMito => "Most mitochondrial, %",
            Knob::MinCells => "Fewest cells with a gene",
            Knob::Doublets => "Expected doublets, %",
            Knob::TopGenes => "Variable genes",
            Knob::Components => "Principal components",
            Knob::Neighbors => "Neighbours",
            Knob::MinDist => "UMAP distance",
            Knob::Resolution => "Cluster resolution",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Knob::MinGenes => "Fewest genes in a cell",
            Knob::MaxGenes => "Most genes in a cell",
            Knob::MaxMito => "Highest mitochondrial share",
            Knob::MinCells => "Fewest cells with the gene",
            Knob::Doublets => "Two cells read as one",
            Knob::TopGenes => "Number of variable genes",
            Knob::Components => "Number of principal components",
            Knob::Neighbors => "Neighbours of each cell",
            Knob::MinDist => "Lower for a tighter UMAP",
            Knob::Resolution => "Higher for more clusters",
        }
    }

    /// How far one press goes, and the least and most it can be.
    fn range(self) -> (f64, f64, f64) {
        match self {
            Knob::MinGenes => (50., 0., 20_000.),
            Knob::MaxGenes => (100., 100., 50_000.),
            Knob::MaxMito => (0.5, 0., 100.),
            Knob::MinCells => (1., 0., 10_000.),
            Knob::Doublets => (0.5, 0.1, 50.),
            Knob::TopGenes => (250., 50., 20_000.),
            Knob::Components => (5., 2., 200.),
            Knob::Neighbors => (5., 2., 200.),
            Knob::MinDist => (0.05, 0., 1.),
            Knob::Resolution => (0.1, 0.05, 10.),
        }
    }

    /// Where a cutoff that is off starts from.
    fn start(self) -> f64 {
        match self {
            Knob::MinGenes => 200.,
            Knob::MaxGenes => 2500.,
            Knob::MaxMito => 5.,
            Knob::MinCells => 3.,
            Knob::Doublets => 5.,
            _ => 1.,
        }
    }

    pub fn get(self, p: &Params) -> Option<f64> {
        match self {
            Knob::MinGenes => p.min_genes,
            Knob::MaxGenes => p.max_genes,
            Knob::MaxMito => p.max_mito,
            Knob::MinCells => p.min_cells,
            Knob::Doublets => p.doublets,
            Knob::TopGenes => Some(p.n_top_genes),
            Knob::Components => Some(p.n_components),
            Knob::Neighbors => Some(p.n_neighbors),
            Knob::MinDist => Some(p.min_dist),
            Knob::Resolution => Some(p.resolution),
        }
    }

    /// Sets it, kept within its range. Nothing turns a cutoff off and leaves the
    /// rest as they are.
    pub fn set(self, p: &mut Params, value: Option<f64>) {
        let (step, least, most) = self.range();
        let value = value.filter(|v| v.is_finite()).map(|v| {
            let v = v.clamp(least, most);
            if step >= 1. {
                v.round()
            } else {
                (v * 1000.).round() / 1000.
            }
        });
        match self {
            Knob::MinGenes => p.min_genes = value,
            Knob::MaxGenes => p.max_genes = value,
            Knob::MaxMito => p.max_mito = value,
            Knob::MinCells => p.min_cells = value,
            Knob::Doublets => p.doublets = value,
            _ => {
                let Some(v) = value else { return };
                match self {
                    Knob::TopGenes => p.n_top_genes = v,
                    Knob::Components => p.n_components = v,
                    Knob::Neighbors => p.n_neighbors = v,
                    Knob::MinDist => p.min_dist = v,
                    _ => p.resolution = v,
                }
            }
        }
    }

    pub fn step(self, p: &mut Params, up: bool) {
        let (step, ..) = self.range();
        let next = match self.get(p) {
            None => self.start(),
            Some(v) => v + if up { step } else { -step },
        };
        self.set(p, Some(next));
    }

    /// What was typed for it, or nothing if it is no number.
    pub fn read(self, text: &str) -> Option<f64> {
        let (step, _, most) = self.range();
        read_number(text, (step < 1.).then_some(most))
    }

    pub fn show(self, p: &Params) -> String {
        match self.get(p) {
            None => "off".into(),
            Some(v) if v.fract() == 0. && self.range().0 >= 1. => thousands(v as usize),
            // All the decimals `set` keeps, or 0.125 would look like 0.12.
            Some(v) => format!("{:?}", (v * 1000.).round() / 1000.),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Group {
    pub name: String,
    pub cells: usize,
    pub color: String,
}

impl Group {
    pub fn hue(&self) -> gpui::Rgba {
        gpui::Rgba::try_from(self.color.as_str()).unwrap_or(gpui::rgb(0x999999))
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Marker {
    pub gene: String,
    pub change: Option<f64>,
    pub p: Option<f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MarkerSet {
    pub group: String,
    pub genes: Vec<Marker>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Suggested {
    pub max_genes: Option<f64>,
    pub max_mito: Option<f64>,
}

/// What the stage shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Embedding,
    Density,
    Genes,
    Blend,
    Elbow,
    Violin,
    Box,
    Ridge,
    Histogram,
    Stacked,
    Sizes,
    Shares,
    Dots,
    Heatmap,
    Matrix,
    Tracks,
    Pair,
    Volcano,
    Markers,
    Conditions,
    Quality,
    Scatter,
    Highest,
    Variable,
    /// Several of the others together. Not among the kinds, as it has a tab of its own.
    Grid,
    /// A cell of a grid that has no plot yet.
    Blank,
}

impl Serialize for View {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.key())
    }
}

impl<'de> Deserialize<'de> for View {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let key = String::deserialize(from)?;
        View::from_key(&key).ok_or_else(|| serde::de::Error::custom("no such plot"))
    }
}

/// The plots by what they are for, as the list to choose from has them. The first kind
/// is headed by the embeddings themselves, which differ from file to file.
pub const KINDS: [(&str, &[View]); 5] = [
    (
        "Dimensional reduction",
        &[View::Density, View::Genes, View::Blend, View::Elbow],
    ),
    (
        "Distribution",
        &[
            View::Violin,
            View::Box,
            View::Ridge,
            View::Histogram,
            View::Stacked,
            View::Sizes,
            View::Shares,
        ],
    ),
    (
        "Expression by group",
        &[
            View::Dots,
            View::Heatmap,
            View::Matrix,
            View::Tracks,
            View::Pair,
        ],
    ),
    (
        "Differential expression",
        &[View::Volcano, View::Markers, View::Conditions],
    ),
    (
        "Quality control",
        &[View::Quality, View::Scatter, View::Highest, View::Variable],
    ),
];

impl View {
    pub fn all() -> impl Iterator<Item = View> {
        std::iter::once(View::Embedding).chain(KINDS.iter().flat_map(|(_, views)| *views).copied())
    }

    /// The name the engine knows it by, and the session file keeps.
    pub fn key(self) -> &'static str {
        match self {
            View::Embedding => "embedding",
            View::Density => "density",
            View::Genes => "genes",
            View::Blend => "blend",
            View::Elbow => "elbow",
            View::Violin => "violin",
            View::Box => "box",
            View::Ridge => "ridge",
            View::Histogram => "histogram",
            View::Stacked => "stacked",
            View::Sizes => "sizes",
            View::Shares => "shares",
            View::Dots => "dotplot",
            View::Heatmap => "heatmap",
            View::Matrix => "matrix",
            View::Tracks => "tracks",
            View::Pair => "pair",
            View::Volcano => "volcano",
            View::Conditions => "conditions",
            View::Markers => "markers",
            View::Quality => "quality",
            View::Scatter => "scatter",
            View::Highest => "highest",
            View::Variable => "variable",
            View::Grid => "grid",
            View::Blank => "blank",
        }
    }

    pub fn from_key(key: &str) -> Option<View> {
        View::all()
            .chain([View::Grid, View::Blank])
            .find(|v| v.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            View::Embedding => "Embedding",
            View::Density => "Density",
            View::Genes => "Genes side by side",
            View::Blend => "Co-expression",
            View::Elbow => "PCA elbow",
            View::Violin => "Violin",
            View::Box => "Box",
            View::Ridge => "Ridge",
            View::Histogram => "Histogram",
            View::Stacked => "Stacked violins",
            View::Sizes => "Group sizes",
            View::Shares => "Shares of samples",
            View::Dots => "Dot plot",
            View::Heatmap => "Heatmap",
            View::Matrix => "Matrix",
            View::Tracks => "Tracks",
            View::Pair => "Gene against gene",
            View::Volcano => "Volcano",
            View::Conditions => "Between conditions",
            View::Markers => "Marker genes",
            View::Quality => "Cell quality",
            View::Scatter => "Counts and genes",
            View::Highest => "Highest expressed",
            View::Variable => "Variable genes",
            View::Grid => "Grid",
            View::Blank => "Empty",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            View::Embedding => "Map of similar cells",
            View::Density => "Where cells are crowded",
            View::Genes => "One map for each gene",
            View::Blend => "Two genes on one map",
            View::Elbow => "Variance of each component",
            View::Violin => "Spread of a gene in each group",
            View::Box => "Median and quartiles of each group",
            View::Ridge => "Stacked curves of each group",
            View::Histogram => "Number of cells at each value",
            View::Stacked => "Small violins of many genes",
            View::Sizes => "Cells in each group",
            View::Shares => "Share of each group in each sample",
            View::Dots => "Mean and share of cells expressing",
            View::Heatmap => "Genes across all cells",
            View::Matrix => "Mean of each gene in each group",
            View::Tracks => "Genes across all cells, as lines",
            View::Pair => "Two genes in each cell",
            View::Volcano => "One group against the rest",
            View::Conditions => "Genes changed between conditions",
            View::Markers => "Top marker genes of each group",
            View::Quality => "Genes, counts and mitochondrial share",
            View::Scatter => "Counts against genes in each cell",
            View::Highest => "Genes with the most counts",
            View::Variable => "Genes chosen for the analysis",
            View::Grid => "Several plots in one picture",
            View::Blank => "A cell of a grid with no plot yet",
        }
    }

    /// Whether it draws the genes that were chosen.
    pub fn takes_genes(self) -> bool {
        self.is_spread()
            || matches!(
                self,
                View::Dots
                    | View::Heatmap
                    | View::Matrix
                    | View::Stacked
                    | View::Tracks
                    | View::Genes
                    | View::Blend
                    | View::Pair
            )
    }

    /// Whether it chooses the genes it draws or names itself, where the user chose none.
    pub fn picks_genes(self) -> bool {
        matches!(
            self,
            View::Highest
                | View::Markers
                | View::Volcano
                | View::Conditions
                | View::Dots
                | View::Heatmap
                | View::Matrix
                | View::Stacked
                | View::Tracks
        )
    }

    /// Whether it splits the cells by a column.
    pub fn takes_group(self) -> bool {
        !self.on_cells()
            && !matches!(
                self,
                View::Quality
                    | View::Scatter
                    | View::Highest
                    | View::Variable
                    | View::Elbow
                    | View::Grid
            )
    }

    /// Whether it shows how one value is spread within the groups: a gene's, or that of
    /// the column the cells are coloured by.
    pub fn is_spread(self) -> bool {
        matches!(
            self,
            View::Violin | View::Box | View::Ridge | View::Histogram
        )
    }

    /// Whether it is drawn on an embedding.
    pub fn on_cells(self) -> bool {
        matches!(
            self,
            View::Embedding | View::Density | View::Genes | View::Blend
        )
    }

    /// Whether it has colours to choose for groups, and for numbers. Those of a map of
    /// the cells depend on what they are coloured by.
    pub fn colors(self, by: Option<Kind>) -> (bool, bool) {
        match self {
            View::Embedding => (by == Some(Kind::Groups), by == Some(Kind::Numbers)),
            View::Heatmap => (true, true),
            View::Sizes | View::Shares | View::Tracks | View::Pair | View::Highest => (true, false),
            View::Density
            | View::Genes
            | View::Scatter
            | View::Stacked
            | View::Dots
            | View::Matrix => (false, true),
            _ => (self.is_spread(), false),
        }
    }
}

/// What the analysis shown did, in words for a paper.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Methods {
    pub paragraphs: Vec<String>,
    pub references: Vec<String>,
    /// What only the user can add to it.
    pub left: Vec<String>,
}

impl Methods {
    /// All that goes into the paper.
    pub fn text(&self) -> String {
        let text = self.paragraphs.join("\n\n");
        format!("{text}\n\nReferences\n\n{}\n", self.references.join("\n"))
    }
}

/// A cell of the analysis as a notebook: the name of a step, and its code.
#[derive(Clone, Debug, Deserialize)]
pub struct NotebookCell {
    pub name: String,
    pub code: String,
}

/// How an analysis would run, as Cytoplex plans it. Without stages there is a reason.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub why: Option<String>,
    pub text: String,
    /// The bytes it would read, and hold at the most.
    pub reads: f64,
    pub memory: f64,
    pub stages: Vec<Stage>,
}

/// Steps of a plan that run together.
#[derive(Clone, Debug, Deserialize)]
pub struct Stage {
    pub steps: Vec<Step>,
    pub how: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Step {
    pub name: String,
    pub what: String,
    pub note: Option<String>,
}

/// What there is in the data, by what it is about.
#[derive(Clone, Debug, Deserialize)]
pub struct Sketch {
    pub cells: Option<usize>,
    pub genes: Option<usize>,
    pub layers: Vec<Part>,
    pub of_cells: Vec<Part>,
    pub of_genes: Vec<Part>,
    pub maps: Vec<Part>,
    pub graphs: Vec<Part>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Part {
    pub name: String,
    pub says: String,
}

/// The name under which the engine notes that a plot was drawn. Each embedding is a plot
/// of its own.
pub fn drawn_key(view: View, embedding: Option<&str>) -> String {
    match (view, embedding) {
        (View::Embedding, Some(name)) => format!("embedding:{name}"),
        _ => view.key().to_string(),
    }
}

/// Whether a map is that of where the cells lie in a tissue, by the names the engine has in `TISSUE`.
pub fn is_tissue(embedding: &str) -> bool {
    ["spatial", "x_spatial"].contains(&embedding.to_lowercase().as_str())
}

/// `X_umap` as UMAP; names nobody would know are left as they are.
pub fn embedding_label(name: &str) -> String {
    match name.strip_prefix("X_").unwrap_or(name) {
        "umap" => "UMAP".into(),
        "pca" => "PCA".into(),
        "tsne" => "t-SNE".into(),
        "pca_harmony" => "PCA, corrected".into(),
        _ if is_tissue(name) => "Spatial".into(),
        other => other.to_string(),
    }
}

/// Things to change of a plot that belong together, as the engine lists them for the plot
/// it drew.
#[derive(Clone, Debug, Deserialize)]
pub struct Section {
    pub title: String,
    pub shelf: Shelf,
    pub options: Vec<Opt>,
}

/// The small tabs of the panel that adjusts a plot, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shelf {
    #[default]
    Plot,
    Scales,
    Labels,
    Style,
    Code,
}

impl Shelf {
    pub const ALL: [Shelf; 5] = [
        Shelf::Plot,
        Shelf::Scales,
        Shelf::Labels,
        Shelf::Style,
        Shelf::Code,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Shelf::Plot => "Plot",
            Shelf::Scales => "Scales",
            Shelf::Labels => "Labels",
            Shelf::Style => "Style",
            Shelf::Code => "Code",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Shelf::Plot => "Layers and data",
            Shelf::Scales => "Axes and colours",
            Shelf::Labels => "Titles and hover text",
            Shelf::Style => "Size, text, legend and theme",
            Shelf::Code => "Python arguments and layers",
        }
    }

    pub fn from_name(name: &str) -> Option<Shelf> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Opt {
    pub key: String,
    pub label: String,
    /// What it does, in a sentence.
    pub about: Option<String>,
    pub kind: OptKind,
    /// What it is unless it is changed. Null where the plot works it out.
    pub default: Value,
    #[serde(default)]
    pub choices: Vec<Choice>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// How far a press goes. A figure without one is only typed.
    pub step: Option<f64>,
    /// Where the first press starts from.
    pub start: Option<f64>,
    /// What is wrong with what was typed.
    pub trouble: Option<String>,
    /// What a figure is called while there is none, or an example of code.
    pub unset: Option<String>,
    /// The option of the layer this one is about.
    pub under: Option<String>,
    /// What was added to the plot, one by one, by the text it was read from.
    #[serde(default)]
    pub pieces: HashMap<String, Vec<String>>,
    /// Whether it is about one plot of a grid, and not the plot shown.
    #[serde(skip)]
    pub of_panel: bool,
}

/// Something there is to add to a plot, as the engine lists it.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Addition {
    pub name: String,
    pub kind: String,
    /// Other ways to write its name.
    pub also: Vec<String>,
    pub about: String,
    /// Whether it is worth a look for the plot shown.
    pub first: bool,
    /// The code to start from: what is before the value to change, the value, and the rest.
    pub before: String,
    pub value: String,
    pub after: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptKind {
    Switch,
    Number,
    Choice,
    Text,
    Color,
    Code,
    /// Columns and genes, with commas between.
    Names,
}

/// A colour as it was typed, `#abc` and `aabbcc` too.
fn hex(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('#').to_lowercase();
    if !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match text.len() {
        6 => Some(format!("#{text}")),
        3 => Some(text.chars().fold("#".into(), |s, c| format!("{s}{c}{c}"))),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Choice {
    pub value: Value,
    pub name: String,
}

/// A number as it was typed, with a comma for the decimals or between thousands.
///
/// `2,500` can be either. It is 2500, as the window writes thousands with a comma, unless that
/// is more than `most`, which is given for what is set in parts of one: a resolution of `1,500`
/// is 1.5. What is no number either way, as `1,23,456`, is not guessed at.
pub fn read_number(text: &str, most: Option<f64>) -> Option<f64> {
    let (whole, point) = match text.split_once('.') {
        Some((whole, _)) => (whole, true),
        None => (text, false),
    };
    let mut parts = whole.trim_start_matches(['-', '+']).split(',');
    let first = parts.next().unwrap_or("");
    // No number of thousands starts with a zero, so `0,500` is a half.
    let grouped = (1..=3).contains(&first.len())
        && !first.starts_with('0')
        && parts.all(|p| p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()));
    let number = |text: String| text.parse().ok().filter(|v: &f64| v.is_finite());
    let as_decimals = || number(text.replace(',', "."));
    match whole.matches(',').count() {
        0 => number(text.into()),
        commas if grouped => {
            let v = number(text.replace(',', ""))?;
            if commas == 1 && !point && most.is_some_and(|most| v > most) {
                return as_decimals();
            }
            Some(v)
        }
        1 if !point => as_decimals(),
        _ => None,
    }
}

/// A number without the `.0` of a whole one.
pub fn figure(v: f64) -> Value {
    if v.fract() == 0. && v.abs() < 1e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

impl Opt {
    /// The value one press further.
    pub fn stepped(&self, now: &Value, up: bool) -> Value {
        let step = self.step.unwrap_or(1.);
        let from = now.as_f64().or(self.start).unwrap_or(0.);
        let to = if up { from + step } else { from - step };
        // 0.1 and 0.2 make 0.30000000000000004.
        self.within((to * 1e4).round() / 1e4)
    }

    pub fn within(&self, v: f64) -> Value {
        figure(
            v.max(self.low.unwrap_or(f64::MIN))
                .min(self.high.unwrap_or(f64::MAX)),
        )
    }

    /// What was typed, or nothing if it cannot be read. Emptied, it is as usual again.
    pub fn read(&self, text: &str) -> Option<Value> {
        let text = text.trim();
        if text.is_empty() || text == self.show(&Value::Null) {
            return Some(self.default.clone());
        }
        match self.kind {
            OptKind::Text | OptKind::Code | OptKind::Names => Some(json!(text)),
            OptKind::Color => hex(text).map(Value::String),
            _ => {
                let fine = self.step.is_some_and(|step| step.fract() != 0.);
                read_number(text, self.high.filter(|_| fine)).map(|v| self.within(v))
            }
        }
    }

    /// A value as the panel writes it.
    pub fn show(&self, value: &Value) -> String {
        if self.kind == OptKind::Choice {
            let named = self.choices.iter().find(|c| c.value == *value);
            return named.map_or(String::new(), |c| c.name.clone());
        }
        match value {
            Value::Null if self.kind == OptKind::Number => {
                self.unset.clone().unwrap_or("auto".into())
            }
            Value::Null if self.kind == OptKind::Color => "own".into(),
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            v => match v.as_f64() {
                Some(v) => figure(v).to_string(),
                None => v.to_string(),
            },
        }
    }
}

/// Everything a plot depends on, except its size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    pub view: View,
    pub embedding: Option<String>,
    pub by: Option<String>,
    pub group: Option<String>,
    pub genes: Vec<String>,
    pub chosen: Option<String>,
    /// The group it is compared with. None is all the other cells.
    #[serde(default)]
    pub against: Option<String>,
    pub labels: bool,
    pub arrows: bool,
    /// The colours of groups and of numbers, where the view has any to choose.
    pub palette: Option<String>,
    pub ramp: Option<String>,
    /// Those chosen for this plot of a grid alone. Otherwise it has those of all plots.
    #[serde(default)]
    pub own_palette: Option<String>,
    #[serde(default)]
    pub own_ramp: Option<String>,
    /// What groups are compared by. None is the engine's usual one.
    #[serde(default)]
    pub test: Option<String>,
    /// The group that stands out among the cells.
    pub lit: Option<String>,
    pub cutoffs: (Option<f64>, Option<f64>, Option<f64>),
    pub dark: bool,
    /// What was changed of the plot itself, by the keys of its options.
    pub tune: Map<String, Value>,
}

/// What can be hidden in a plot that chooses its genes itself.
#[derive(Clone, Debug, Deserialize)]
pub struct Hiding {
    /// Genes seldom of interest that the data have.
    pub kinds: Vec<GeneKind>,
    /// The genes the plot has, and those it would have but for being hidden.
    pub drawn: Vec<String>,
    pub left: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GeneKind {
    pub name: String,
    pub genes: Vec<String>,
}

/// The tests that rank the genes of a group, as Cytoplex and the user call them.
pub const TESTS: [(&str, &str); 2] = [("wilcoxon", "Wilcoxon"), ("t-test", "t-test")];

impl Look {
    /// The request, with only what this view reads: a change to anything else then
    /// leaves the plot, and the engine's copy of it, as they are.
    ///
    /// `hidden` are the genes left out wherever a plot chooses its genes itself.
    pub fn spec(&self, width: u32, height: u32, scale: f32, hidden: &[String]) -> Value {
        let mut spec = json!({
            "view": self.view.key(),
            "dark": self.dark,
            "width": width,
            "height": height,
            "scale": scale,
        });
        let mut put = |k: &str, v: Value| spec[k] = v;
        if let Some(palette) = &self.palette {
            put("palette", json!(palette));
        }
        if let Some(ramp) = &self.ramp {
            put("ramp", json!(ramp));
        }
        if !self.tune.is_empty() {
            put("tune", json!(self.tune));
        }
        let chosen = self.view.takes_genes() && !self.genes.is_empty();
        if self.view.picks_genes() && !chosen && !hidden.is_empty() {
            put("hidden", json!(hidden));
        }
        match self.view {
            view if view.on_cells() => {
                put("embedding", json!(self.embedding));
                put("arrows", json!(self.arrows));
                if view == View::Embedding {
                    put("by", json!(self.by));
                    put("labels", json!(self.labels));
                    put("lit", json!(self.lit));
                }
                if view.takes_genes() {
                    put("genes", json!(self.genes));
                }
            }
            View::Quality | View::Scatter => {
                let (min_genes, max_genes, max_mito) = self.cutoffs;
                put(
                    "cutoffs",
                    json!({"min_genes": min_genes, "max_genes": max_genes, "max_mito": max_mito}),
                );
            }
            View::Elbow | View::Highest | View::Variable | View::Grid | View::Blank => {}
            _ => {
                put("group", json!(self.group));
                if self.view.takes_genes() {
                    put("genes", json!(self.genes));
                }
                if self.view.is_spread() {
                    put("by", json!(self.by));
                }
                let ranks = match self.view {
                    View::Volcano | View::Markers => true,
                    // They draw the markers where no genes are chosen.
                    View::Dots | View::Heatmap | View::Matrix | View::Stacked | View::Tracks => {
                        self.genes.is_empty()
                    }
                    _ => false,
                };
                if ranks {
                    put("test", json!(self.test));
                }
                if self.view == View::Conditions {
                    put("chosen", json!(self.chosen));
                }
                if self.view == View::Volcano {
                    put("chosen", json!(self.chosen));
                    put("against", json!(self.against));
                }
            }
        }
        spec
    }
}

// ---------------------------------------------------------------------------
// What is under the pointer
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct RawLayer {
    targets: RawTargets,
    lines: Vec<RawLine>,
    marker: Option<RawColors>,
}

/// The colours of the marks, as `#rrggbb`. A code below nought is a mark without one.
#[derive(Deserialize)]
struct RawColors {
    values: Vec<Option<String>>,
    codes: Vec<i64>,
}

/// What a mark says, and the colour it is drawn in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tip {
    pub lines: Vec<(String, String)>,
    /// What it would say as well, but was told not to show.
    pub hidden: Vec<String>,
    pub color: Option<u32>,
}

/// The colours of the marks of one layer.
enum Colors {
    Each(RawColors),
    /// They share one, which is not told but can be seen.
    Same(Option<u32>),
}

impl Colors {
    fn of(&self, mark: u32) -> Option<u32> {
        match self {
            Colors::Same(color) => *color,
            Colors::Each(all) => {
                let code = usize::try_from(*all.codes.get(mark as usize)?).ok()?;
                let hex = all.values.get(code)?.as_deref()?.strip_prefix('#')?;
                u32::from_str_radix(hex.get(..6)?, 16).ok()
            }
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RawTargets {
    x: Vec<f32>,
    y: Vec<f32>,
    /// Of points.
    radius: Vec<f32>,
    /// Of bars, boxes and tiles, whose place is their upper left.
    width: Vec<f32>,
    height: Vec<f32>,
    /// What says the text of each, where marks were left out.
    rows: Option<Vec<u32>>,
}

#[derive(Clone, Debug, Deserialize)]
struct RawLine {
    label: String,
    values: Vec<Value>,
    /// Below nought where there is nothing to say.
    codes: Vec<i64>,
    /// Known of the mark, and not shown.
    #[serde(default)]
    hidden: bool,
}

impl RawLine {
    /// What it says of a mark, if anything.
    fn of(&self, mark: u32) -> Option<String> {
        let code = usize::try_from(*self.codes.get(mark as usize)?).ok()?;
        match self.values.get(code)? {
            Value::String(s) => Some(s.clone()),
            Value::Null => None,
            v => Some(v.to_string()),
        }
    }
}

/// What Cellestial calls the name of a cell.
const CELL: &str = "Barcode";

/// Whether a place is inside a loop. Where it crosses itself, what it goes around twice is
/// outside, as it is drawn.
fn is_within(x: f32, y: f32, around: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let Some(mut last) = around.last() else {
        return false;
    };
    for next in around {
        let crosses = (next.1 > y) != (last.1 > y);
        if crosses && x < (last.0 - next.0) * (y - next.1) / (last.1 - next.1) + next.0 {
            inside = !inside;
        }
        last = next;
    }
    inside
}

/// The points of a plot and what each says, sorted into squares so the one under the
/// pointer is found without looking at the rest.
#[derive(Default)]
pub struct Tips {
    points: Vec<(f32, f32, f32, u32, u32)>,
    /// Bars, boxes and tiles: from, to, and which they are. The last is on top.
    rects: Vec<([f32; 2], [f32; 2], u32, u32)>,
    lines: Vec<Vec<RawLine>>,
    colors: Vec<Colors>,
    squares: std::collections::HashMap<(i32, i32), Vec<u32>>,
}

const SQUARE: f32 = 16.;

impl Tips {
    /// `seen` is the colour the picture has at a place on the plot.
    pub fn read(value: Value, seen: impl Fn(f32, f32) -> Option<u32>) -> Tips {
        let layers: Vec<RawLayer> = serde_json::from_value(value).unwrap_or_default();
        let mut tips = Tips::default();
        for (n, layer) in layers.into_iter().enumerate() {
            let t = layer.targets;
            tips.colors.push(match layer.marker {
                Some(each) => Colors::Each(each),
                // Something may be drawn over some of the marks, but not over most.
                None => {
                    // Where the middle of each is.
                    let half = |sides: &[f32], i| sides.get(i).map_or(0., |s| s / 2.);
                    let middles =
                        t.x.iter()
                            .zip(&t.y)
                            .enumerate()
                            .map(|(i, (x, y))| (x + half(&t.width, i), y + half(&t.height, i)));
                    let mut times = std::collections::HashMap::<u32, usize>::new();
                    for color in middles.filter_map(|(x, y)| seen(x, y)) {
                        *times.entry(color).or_default() += 1;
                    }
                    let most = times.into_iter().max_by_key(|&(color, n)| (n, color));
                    Colors::Same(most.map(|(color, _)| color))
                }
            });
            let row = |i: usize| match &t.rows {
                Some(rows) => rows.get(i).copied().unwrap_or(u32::MAX),
                None => i as u32,
            };
            let sizes = t.width.iter().zip(&t.height);
            for (i, ((&x, &y), (&w, &h))) in t.x.iter().zip(&t.y).zip(sizes).enumerate() {
                tips.rects.push(([x, y], [x + w, y + h], n as u32, row(i)));
            }
            for (i, ((&x, &y), &r)) in t.x.iter().zip(&t.y).zip(&t.radius).enumerate() {
                let square = ((x / SQUARE) as i32, (y / SQUARE) as i32);
                tips.squares
                    .entry(square)
                    .or_default()
                    .push(tips.points.len() as u32);
                tips.points.push((x, y, r, n as u32, row(i)));
            }
            tips.lines.push(layer.lines);
        }
        tips
    }

    /// The names of the cells whose points are inside a loop, each once.
    pub fn cells_within(&self, around: &[(f32, f32)]) -> Vec<String> {
        let mut found = std::collections::HashSet::new();
        let inside = self.points.iter().filter(|p| is_within(p.0, p.1, around));
        inside
            .filter_map(|&(.., layer, i)| {
                let lines = &self.lines[layer as usize];
                lines.iter().find(|line| line.label == CELL)?.of(i)
            })
            .filter(|cell| found.insert(cell.clone()))
            .collect()
    }

    /// What the nearest point within reach of a place on the plot says, or else the bar, box
    /// or tile there.
    pub fn at(&self, x: f32, y: f32) -> Option<Tip> {
        let (sx, sy) = ((x / SQUARE) as i32, (y / SQUARE) as i32);
        let mut best: Option<(f32, u32)> = None;
        for square in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (sx + dx, sy + dy))) {
            for &p in self.squares.get(&square).into_iter().flatten() {
                let (px, py, r, ..) = self.points[p as usize];
                // How far outside the mark, so a small one beside a large one is
                // still found; a little slack, as small marks are hard to hit.
                let away = ((px - x).powi(2) + (py - y).powi(2)).sqrt();
                if away <= r + 2.5 && best.is_none_or(|(d, _)| away < d) {
                    best = Some((away, p));
                }
            }
        }
        let (layer, i) = match best {
            Some((_, p)) => (self.points[p as usize].3, self.points[p as usize].4),
            None => self
                .rects
                .iter()
                .rev()
                .find(|(from, to, ..)| {
                    (from[0]..=to[0]).contains(&x) && (from[1]..=to[1]).contains(&y)
                })
                .map(|(_, _, layer, i)| (*layer, *i))?,
        };
        let (mut lines, mut hidden) = (Vec::new(), Vec::new());
        for line in &self.lines[layer as usize] {
            match line.of(i) {
                Some(value) if line.hidden => hidden.push(value),
                Some(value) => lines.push((line.label.clone(), value)),
                None => {}
            }
        }
        Some(Tip {
            lines,
            hidden,
            color: self.colors[layer as usize].of(i),
        })
    }
}

/// 4779 as 4,779: the counts are easier to size up at a glance.
/// How long an analysis took, and the most memory the engine had meanwhile, in bytes.
#[derive(Clone, Debug, Deserialize)]
pub struct Cost {
    pub seconds: f64,
    pub memory: Option<f64>,
}

/// So long, as it is said at a glance.
pub fn duration(seconds: f64) -> String {
    let whole = seconds.round() as u64;
    match whole {
        _ if seconds < 9.95 => format!("{seconds:.1} s"),
        0..60 => format!("{whole} s"),
        60..3600 => format!("{} min {} s", whole / 60, whole % 60),
        _ => format!("{} h {} min", whole / 3600, whole % 3600 / 60),
    }
}

pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// One line of the search: a gene, or a column of the cells.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Gene(String),
    Column(String),
}

impl Hit {
    pub fn name(&self) -> &str {
        match self {
            Hit::Gene(n) | Hit::Column(n) => n,
        }
    }
}

/// Genes and columns that match, the closest first: the name itself, then those that
/// start with it, then those that hold it somewhere; of two alike, the gene that varies more.
pub fn search(info: &Info, text: &str, most: usize) -> Vec<Hit> {
    // Nothing is coloured by a column of texts.
    find(info, text, most, |c| c.kind != Kind::Text)
}

/// What can be said of a cell besides `there`: the columns and then the genes that vary most, or
/// those that match a text.
pub fn to_tell(info: &Info, text: &str, there: &[String], most: usize) -> Vec<Hit> {
    // They are kept with commas between.
    let new = |name: &String| !there.contains(name) && !name.contains(',');
    let mut found = if text.trim().is_empty() {
        let columns = info.columns.iter().map(|c| Hit::Column(c.name.clone()));
        let genes = suggest(info, there, most).into_iter().map(Hit::Gene);
        return columns
            .filter(|c| new(&c.name().to_string()))
            .chain(genes)
            .collect();
    } else {
        find(info, text, most + there.len(), |_| true)
    };
    found.retain(|hit| new(&hit.name().to_string()));
    found.truncate(most);
    found
}

fn find(info: &Info, text: &str, most: usize, of: impl Fn(&Column) -> bool) -> Vec<Hit> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, usize, Hit)> = Vec::new();
    let mut look = |name: &String, place: usize, hit: fn(String) -> Hit| {
        let lower = name.to_lowercase();
        let rank = if lower == text {
            0
        } else if lower.starts_with(&text) {
            1
        } else if lower.contains(&text) {
            2
        } else {
            return;
        };
        found.push((rank, place, hit(name.clone())));
    };
    for column in info.columns.iter().filter(|c| of(c)) {
        look(&column.name, 0, Hit::Column);
    }
    for (i, gene) in info.genes.iter().enumerate() {
        look(gene, i + 1, Hit::Gene);
    }
    found.sort_by_key(|f| (f.0, f.1));
    found.truncate(most);
    found.into_iter().map(|(_, _, hit)| hit).collect()
}

/// Genes to begin with: those that vary most, without those chosen already.
pub fn suggest(info: &Info, chosen: &[String], most: usize) -> Vec<String> {
    info.genes
        .iter()
        .take(info.variable)
        .filter(|g| !chosen.contains(g))
        .take(most)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_found_inside_a_loop() {
        // A square, and one whose sides cross, like a bow tie.
        let square = [(0., 0.), (10., 0.), (10., 10.), (0., 10.)];
        assert!(is_within(5., 5., &square) && !is_within(11., 5., &square));
        let tie = [(0., 0.), (10., 10.), (10., 0.), (0., 10.)];
        assert!(is_within(9., 5., &tie) && !is_within(5., 9., &tie));
        assert!(!is_within(5., 5., &[]));
        let points = json!([{
            "targets": { "x": [5., 50., 6.], "y": [5., 5., 6.], "radius": [2., 2., 2.] },
            "lines": [{ "label": "Barcode", "values": ["a", "b"], "codes": [1, 0, 1] }],
        }]);
        assert_eq!(Tips::read(points, |_, _| None).cells_within(&square), ["b"]);
    }

    #[test]
    fn what_a_tooltip_can_say_is_listed() {
        let column = |name: &str, kind: &str| {
            serde_json::from_value::<Column>(json!({ "name": name, "kind": kind })).unwrap()
        };
        let info = Info {
            columns: vec![
                column("leiden", "groups"),
                column("note", "text"),
                column("a, b", "numbers"),
                column("total", "numbers"),
            ],
            genes: ["LYZ", "TOTAL2", "CD3E"].map(String::from).to_vec(),
            variable: 2,
            ..Default::default()
        };
        let names = |text: &str, there: &[&str], most| {
            let there: Vec<_> = there.iter().map(|n| n.to_string()).collect();
            let found = to_tell(&info, text, &there, most);
            let names = found.iter().map(|h| h.name().to_string());
            names.collect::<Vec<_>>().join(" ")
        };
        // All columns come before the genes, but one that could not be told from two.
        assert_eq!(names("", &[], 9), "leiden note total LYZ TOTAL2");
        assert_eq!(names("", &["leiden", "LYZ"], 9), "note total TOTAL2");
        assert_eq!(names("tot", &[], 9), "total TOTAL2");
        assert_eq!(names("tot", &["total"], 1), "TOTAL2");
        assert_eq!(names("not", &[], 9), "note");
        assert_eq!(names("cd3", &[], 9), "CD3E");
        // A column of texts is nothing to colour by.
        assert_eq!(search(&info, "not", 9), []);
    }

    #[test]
    fn maps_are_called_as_they_are_known() {
        for (name, label) in [
            ("X_umap", "UMAP"),
            ("spatial", "Spatial"),
            ("X_spatial", "Spatial"),
            ("X_mine", "mine"),
        ] {
            assert_eq!(embedding_label(name), label);
        }
        assert!(is_tissue("spatial") && !is_tissue("X_umap"));
    }

    #[test]
    fn the_closest_name_is_found_first() {
        let info = Info {
            genes: ["CD3D", "CD3E", "CD3", "ACD3", "LYZ"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        };
        let names: Vec<_> = search(&info, "cd3", 10)
            .iter()
            .map(|h| h.name().to_string())
            .collect();
        assert_eq!(names, ["CD3", "CD3D", "CD3E", "ACD3"]);
        // The genes are in the order of how much they vary.
        let info = Info {
            genes: ["ACD3", "CD3E", "CD3GAP", "CD3D"]
                .map(String::from)
                .to_vec(),
            variable: 3,
            ..info
        };
        let hits = search(&info, "cd3", 10);
        let names: Vec<_> = hits.iter().map(|h| h.name()).collect();
        assert_eq!(names, ["CD3E", "CD3GAP", "CD3D", "ACD3"]);
        assert_eq!(suggest(&info, &["CD3E".into()], 5), ["ACD3", "CD3GAP"]);
        assert!(search(&info, "  ", 10).is_empty());
    }

    #[test]
    fn knobs_step_within_their_range_and_cutoffs_turn_off() {
        let mut p = Params::default();
        assert_eq!(Knob::MaxGenes.show(&p), "off");
        Knob::MaxGenes.step(&mut p, true);
        assert_eq!(Knob::MaxGenes.show(&p), "2,500");
        Knob::MaxGenes.set(&mut p, None);
        assert_eq!(p.max_genes, None);
        Knob::MinDist.set(&mut p, Some(7.));
        assert_eq!(p.min_dist, 1.);
        // Not a cutoff, so it cannot be off.
        Knob::Neighbors.set(&mut p, None);
        assert_eq!(p.n_neighbors, 15.);
        for _ in 0..3 {
            Knob::Resolution.step(&mut p, true);
        }
        assert_eq!(Knob::Resolution.show(&p), "1.3");
    }

    #[test]
    fn a_comma_is_read_as_it_was_meant() {
        for (text, meant) in [
            ("0,5", Some(0.5)),
            ("7,5", Some(7.5)),
            (",5", Some(0.5)),
            ("0,500", Some(0.5)),
            ("-0,5", Some(-0.5)),
            ("12,3456", Some(12.3456)),
            ("2500,5", Some(2500.5)),
            ("2,500", Some(2500.)),
            ("-2,500", Some(-2500.)),
            ("1,234,567", Some(1_234_567.)),
            ("1,234.5", Some(1234.5)),
            ("0.5", Some(0.5)),
            ("1e3", Some(1000.)),
            ("1,23,456", None),
            ("0,123,456", None),
            ("1.234,5", None),
            ("2,5.5", None),
            (",", None),
            ("", None),
            ("nan", None),
            ("high", None),
        ] {
            assert_eq!(read_number(text, None), meant, "{text}");
        }
        // Where thousands are out of the question, they were not meant.
        assert_eq!(Knob::Resolution.read("1,500"), Some(1.5));
        assert_eq!(Knob::MaxMito.read("12,345"), Some(12.345));
        assert_eq!(Knob::MaxGenes.read("2,500"), Some(2500.));
        // Nobody asks for 60 genes and a half: this is too many, not 60.
        assert_eq!(Knob::MaxGenes.read("60,500"), Some(60_500.));

        let option = |high: f64, step: f64| Opt {
            kind: OptKind::Number,
            high: Some(high),
            step: Some(step),
            ..serde_json::from_value(json!({
                "key": "size", "label": "Size", "kind": "number", "default": null
            }))
            .unwrap()
        };
        assert_eq!(option(12., 0.5).read("7,5"), Some(json!(7.5)));
        assert_eq!(option(12., 0.5).read("2,500"), Some(json!(2.5)));
        assert_eq!(option(4000., 20.).read("2,500"), Some(json!(2500)));
        assert_eq!(option(4000., 20.).read("10,000"), Some(json!(4000)));
    }

    #[test]
    fn what_a_knob_shows_is_what_it_is_set_to() {
        let mut p = Params::default();
        for (typed, shown) in [("0,5", "0.5"), ("0,125", "0.125"), ("1", "1.0")] {
            Knob::Resolution.set(&mut p, Knob::Resolution.read(typed));
            assert_eq!(Knob::Resolution.show(&p), shown);
        }
    }

    #[test]
    fn settings_kept_before_there_were_as_many_are_read() {
        let mut kept = json!(Params::default());
        let fields = kept.as_object_mut().unwrap();
        fields.retain(|name, _| {
            !name.contains("doublet") && !["batch", "flavor", "metric"].contains(&name.as_str())
        });
        fields.insert("resolution".into(), json!(0.4));
        let read: Params = serde_json::from_value(kept).unwrap();
        assert_eq!(
            (read.resolution, read.doublets, read.batch),
            (0.4, None, None)
        );
        assert_eq!((&*read.flavor, &*read.metric), ("seurat", "euclidean"));
    }

    #[test]
    fn a_time_is_said_as_people_say_it() {
        for (seconds, said) in [
            (0.34, "0.3 s"),
            (9.96, "10 s"),
            (59.4, "59 s"),
            (59.6, "1 min 0 s"),
            (133., "2 min 13 s"),
            (3870., "1 h 4 min"),
        ] {
            assert_eq!(duration(seconds), said);
        }
    }

    #[test]
    fn the_nearest_point_under_the_pointer_speaks() {
        let tips = Tips::read(
            json!([{
                "panel": [0, 0, 1, 1],
                "targets": {"kind": "points", "x": [10., 15.9, 200.], "y": [10., 10., 40.], "radius": [2., 2., 9.]},
                "lines": [
                    {"label": "Barcode", "values": ["a", "b", "c"], "codes": [0, 1, 2], "hidden": true},
                    {"label": "leiden", "values": ["0", "1"], "codes": [0, 1, 1]},
                ],
            }]),
            |_, _| None,
        );
        let said = |x, y| tips.at(x, y).map(|t| t.lines[0].1.clone());
        // What is not shown is still known, or cells could not be drawn around.
        let tip = tips.at(11., 10.).unwrap();
        assert_eq!((tip.lines.len(), tip.hidden), (1, vec!["a".to_string()]));
        let square = [(0., 0.), (12., 0.), (12., 20.), (0., 20.)];
        assert_eq!(tips.cells_within(&square), ["a"]);
        assert_eq!(said(11., 10.).as_deref(), Some("0"));
        // Across the edge of a square.
        assert_eq!(said(16.5, 10.).as_deref(), Some("1"));
        assert_eq!(said(209., 40.).as_deref(), Some("1"));
        assert_eq!(said(100., 100.), None);
    }

    #[test]
    fn a_mark_is_told_with_its_colour() {
        let layer = |x: [f32; 3], marker: Value| {
            json!({
                "targets": {"x": x, "y": [10., 10., 10.], "radius": [2., 2., 2.]},
                "lines": [{"label": "leiden", "values": ["0"], "codes": [0, 0, 0]}],
                "marker": marker,
            })
        };
        // Each its own, and one without. Then a layer of one colour, which the picture
        // shows but for the mark that something covers.
        let each = json!({"label": null, "values": ["#ff8000", "#0000ff"], "codes": [1, 0, -1]});
        let tips = Tips::read(
            json!([
                layer([10., 50., 90.], each),
                layer([210., 250., 290.], json!(null))
            ]),
            |x, _| Some(if x == 250. { 0xffffff } else { 0x202020 }),
        );
        let color = |x| tips.at(x, 10.).unwrap().color;
        assert_eq!(
            [10., 50., 90.].map(color),
            [Some(0xff), Some(0xff8000), None]
        );
        assert_eq!([210., 250., 290.].map(color), [Some(0x202020); 3]);
    }

    #[test]
    fn bars_speak_under_the_points_on_them() {
        let lines =
            |codes: Value| json!([{"label": "g", "values": ["a", "b", "c"], "codes": codes}]);
        let tips = Tips::read(
            json!([
                // The second lies over the first. The row of a third was left out.
                {"targets": {"kind": "rects", "x": [0., 50.], "y": [0., 0.],
                             "width": [100., 50.], "height": [100., 40.], "rows": [0, 2]},
                 "lines": lines(json!([0, 1, 2]))},
                {"targets": {"kind": "points", "x": [20.], "y": [50.], "radius": [2.],
                             "rows": [1]},
                 "lines": lines(json!([-1, 1]))},
            ]),
            |x, y| Some((x + y) as u32),
        );
        let said = |x, y| tips.at(x, y).map(|t| t.lines[0].1.clone());
        assert_eq!(said(10., 90.).as_deref(), Some("a"));
        assert_eq!(said(75., 20.).as_deref(), Some("c"));
        assert_eq!(said(21., 50.).as_deref(), Some("b"));
        assert_eq!(said(101., 90.), None);
        // Their colour is that in their middle.
        assert_eq!(tips.at(10., 90.).unwrap().color, Some(100));
    }

    #[test]
    fn a_request_holds_only_what_the_view_reads() {
        let mut look = Look {
            view: View::Dots,
            embedding: Some("X_umap".into()),
            by: Some("LYZ".into()),
            group: Some("leiden".into()),
            genes: vec!["LYZ".into()],
            chosen: None,
            against: None,
            test: None,
            labels: true,
            arrows: false,
            palette: None,
            ramp: Some("brewer:Blues".into()),
            own_palette: None,
            own_ramp: None,
            lit: None,
            cutoffs: (None, None, None),
            dark: false,
            tune: Map::new(),
        };
        assert!(look.spec(10, 10, 1., &[]).get("tune").is_none());
        let spec = look.spec(10, 10, 1., &[]);
        assert!(spec.get("by").is_none());
        assert_eq!(spec["genes"], json!(["LYZ"]));
        assert_eq!(spec["ramp"], json!("brewer:Blues"));
        assert!(spec.get("palette").is_none());
        look.view = View::Embedding;
        assert_eq!(look.spec(10, 10, 1., &[])["by"], json!("LYZ"));
        look.view = View::Blend;
        let spec = look.spec(10, 10, 1., &[]);
        assert_eq!(spec["embedding"], json!("X_umap"));
        assert_eq!(spec["genes"], json!(["LYZ"]));
        assert!(spec.get("group").is_none() && spec.get("by").is_none());

        // Genes are hidden only where the plot chooses them, and never those the user chose.
        let hidden = ["LYZ".to_string()];
        let mut hides = |view, genes: &[&str]| {
            look.view = view;
            look.genes = genes.iter().map(|g| g.to_string()).collect();
            look.spec(10, 10, 1., &hidden).get("hidden").is_some()
        };
        assert!(hides(View::Highest, &["LYZ"]) && hides(View::Dots, &[]));
        assert!(!hides(View::Dots, &["LYZ"]) && !hides(View::Embedding, &[]));
    }

    #[test]
    fn options_are_stepped_and_typed() {
        let read = |text: &str| serde_json::from_str::<Opt>(text).unwrap();
        let size = read(
            r#"{"key": "size", "label": "", "kind": "number", "default": null,
                "low": 0.1, "high": 1, "step": 0.2, "start": 0.5}"#,
        );
        assert_eq!(size.stepped(&Value::Null, true), json!(0.7));
        assert_eq!(size.stepped(&json!(0.1), true), json!(0.3));
        assert_eq!(size.stepped(&json!(0.9), true), json!(1));
        assert_eq!(size.stepped(&json!(0.2), false), json!(0.1));
        assert_eq!(size.read("0,4"), Some(json!(0.4)));
        assert_eq!(size.read("40"), Some(json!(1)));
        assert_eq!(size.read(""), Some(Value::Null));
        assert_eq!((size.read("wide"), size.read("inf")), (None, None));
        assert_eq!(size.show(&Value::Null), "auto");
        assert_eq!(size.show(&json!(1.0)), "1");
        // The end of an axis is any number.
        let end = read(r#"{"key": "x_to", "label": "", "kind": "number", "default": null}"#);
        assert_eq!(end.read("-12.5"), Some(json!(-12.5)));
        let title = read(r#"{"key": "title", "label": "", "kind": "text", "default": null}"#);
        assert_eq!(title.read(" T cells "), Some(json!("T cells")));
        assert_eq!(title.show(&Value::Null), "");
        let ink = read(r#"{"key": "ink", "label": "", "kind": "color", "default": null}"#);
        assert_eq!(ink.read("2F6fe8"), Some(json!("#2f6fe8")));
        assert_eq!(ink.read("#fa0"), Some(json!("#ffaa00")));
        assert_eq!((ink.read("red"), ink.read("#12")), (None, None));
    }

    #[test]
    fn a_palette_of_the_first_version_is_found() {
        let list: Vec<Palette> = ["cellestial", "npg:nrc", "viridis:magma", "viridis:viridis"]
            .map(|key| Palette {
                key: key.into(),
                name: String::new(),
                family: String::new(),
                colors: Vec::new(),
            })
            .into();
        for (was, is) in [
            ("npg", "npg:nrc"),
            ("viridis", "viridis:viridis"),
            ("viridis:magma", "viridis:magma"),
            ("mako", "cellestial"),
        ] {
            assert_eq!(palette_key(&list, was), is);
        }
    }

    #[test]
    fn every_view_is_in_the_list_once() {
        let all: Vec<View> = View::all().collect();
        let keys: std::collections::HashSet<&str> = all.iter().map(|v| v.key()).collect();
        assert_eq!((all.len(), keys.len()), (24, 24));
        assert!(all.iter().all(|v| View::from_key(v.key()) == Some(*v)));
    }
}
