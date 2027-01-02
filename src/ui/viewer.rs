//! A tab: one dataset, the panel that describes it, and the plot in front.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use gpui::{
    canvas, deferred, div, point, prelude::*, px, relative, size, Animation, AnimationExt, App,
    Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels, Point, RenderImage, ScrollWheelEvent,
    SharedString, Subscription, Task, Window,
};
use serde_json::{json, Map, Value};

use crate::data::{
    drawn_key, embedding_label, is_tissue, palette_key, search, suggest, thousands, Column,
    GeneKind, Group, Hiding, Hit, Info, Kind, Knob, Look, MarkerSet, NotebookCell, Opt, OptKind,
    Params, Plan, Section, Shelf, Sketch, Suggested, Tip, Tips, View, FLAVORS, KINDS, METRICS,
    TESTS,
};
use crate::engine::{self, Answer};
use crate::settings::{self, Settings};
use crate::theme;
use crate::ui::dataset::{
    self, bring_forward, file_of, origin_name, Busy, Dataset, Failure, Known, Lost, SAMPLE, SAMPLES,
};
use crate::ui::input::{InputEvent, TextInput};
use crate::ui::parts::{
    card, chip, clip, divide, group, hang, heading, item, keys, label, menu, named_tip, pill,
    primary, secondary, spaced, swallow, swatch, tab, tip, toggle, trouble,
};
use crate::ui::progress::Progress;

mod active;
mod adding;
mod bar;
pub mod behind;
mod cells;
mod closer;
mod clusters;
mod combining;
mod compare;
mod export;
pub mod grid;
mod hiding;
mod methods;
mod pages;
mod picking;
mod public;
mod questions;
mod scores;
mod splits;
mod steps;
mod subsets;
mod telling;
mod trajectory;

/// The room left round a plot: above it for the hint, and below it for the pills.
const ABOVE: f32 = 30.;
/// How many groups are listed before the rest is asked for, and how many are too few to hide.
const FEW: usize = 12;
const SPARE: usize = 2;
/// A button over the plot, in that strip.
const SWITCH: f32 = 24.;
/// The options that are on or off and show in the plot, which have a button there, with its icon.
/// The panel lists them too, with what else there is.
const OVER: [(&str, &str); 12] = [
    ("tissue", "tissue"),
    ("depth", "cube"),
    ("outline", "outline"),
    ("contours", "contours"),
    ("points", "points"),
    ("box", "box"),
    ("mean", "mean"),
    ("test", "test"),
    ("counts", "counts"),
    ("correlation", "correlation"),
    ("cutoffs", "cutoffs"),
    ("threshold_lines", "cutoffs"),
];
/// Why spots of a tissue get no cell types.
const SPOTS: &str = "Each spot holds several cells";
/// The option of the panel that leaves the names out of one plot.
const NAMES: &str = "names";
/// How wide the list beside the analysis is, with the plots it is judged by.
/// How wide the panel is that adjusts the plot.
const SIDEBAR: f32 = 300.;
/// The least width of the view: what the smallest window has beside both panels.
const NARROWEST: f32 = 359.;
const BELOW: f32 = 56.;
const ASIDE: f32 = 22.;
/// How much sharper than the screen a plot magnified this much is drawn. In steps, so a turn
/// of the wheel does not draw it over and over, and at least a whole step ahead, so the next
/// picture is there before this one looks soft. Never more than twice what is shown: beyond
/// that, thin lines break up when the picture is made smaller.
fn sharpness(zoom: f32) -> f32 {
    if zoom <= 1. {
        return 1.;
    }
    2f32.powf(((zoom.log2() * 2.).floor() + 2.) / 2.)
}

/// How wide the panel at the left is in a window: as wide as it was dragged, where that leaves room
/// for the view beside it and the panel at the right.
pub fn side_width(window: &Window) -> f32 {
    let list = if theme::sidebar() { SIDEBAR } else { 0. };
    let most = f32::from(window.viewport_size().width) - list - NARROWEST - 1.;
    theme::side_width().min(most).max(theme::SIDE_WIDTH)
}

/// How far a plot is made smaller: to half its size.
const FARTHEST: f32 = 0.5;
/// The longest side of a plot's picture, in pixels.
const LARGEST: f32 = 4096.;
/// The furthest it is magnified.
const CLOSEST: f32 = 12.;
/// How many genes a plot of many is given.
const MANY_GENES: usize = 40;

/// A plot as it was drawn.
struct Picture {
    image: Arc<RenderImage>,
    /// The size it was laid out at, which its tips are measured in.
    width: f32,
    height: f32,
    tips: Tips,
    /// Where each plot of a grid is, and the cells that are empty.
    cells: Vec<grid::Cell>,
    blanks: Vec<grid::Empty>,
    dark: bool,
    /// Whether its panels have another shape than it has alone, if it is one plot with several.
    squeezed: Option<bool>,
    /// What has to be known to read it, if there is anything.
    about: Option<String>,
    /// What can be hidden in it, or in each plot of a grid. None where it does not choose its genes.
    hiding: Vec<Option<Hiding>>,
    key: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dropdown {
    Open,
    Save,
    By,
    /// The subsets of the file, and in the card for a new one its groups and what it is corrected for.
    Subsets,
    SubsetGroup,
    SubsetBatch,
    /// What else can be said of a cell in its tooltip.
    Telling,
    GroupBy,
    Chosen,
    Against,
    Palette,
    /// What can be read about the analysis.
    Report,
    /// The plots of the analysis, where their icons have no room.
    Plots,
    /// The ways to lay several plots out.
    Layout,
    AddPlot,
    ChangePlot,
    /// The samples doublets are looked for within, and those corrected for.
    DoubletBatch,
    Batch,
    Test,
    /// The tissues cell types are suggested for.
    Tissue,
    Flavor,
    Metric,
    /// The groups a trajectory can start with.
    Start,
    /// What the activity of is looked for, and the group it is listed for.
    Network,
    ActiveIn,
    /// Of the card a plot is exported from.
    Unit,
    Resolution,
    Shade,
    /// What can be done with the plot, where it was pressed.
    Plot,
    /// The choices of an option, by its section and its place there.
    Option(usize, usize),
}

/// The column whose groups were compared, and the test that did it.
type Ranked = (String, String);

/// The parts of the panel under the card, each a row that opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    // The steps of the analysis, of which one is open at a time.
    Filtering,
    Doublets,
    Features,
    Components,
    Neighbours,
    Clustering,
    Groups,
    /// Within the groups, those past the first `FEW`.
    AllGroups,
    Genes,
    Scores,
    Columns,
    Trajectory,
    Active,
}

/// How far the cell types of the groups of a column are.
#[derive(Clone, Debug, PartialEq)]
enum Typing {
    No,
    /// The model of this tissue is not here, and may be downloaded or not.
    Asking(String),
    Working,
    /// By a tissue, column and group, what its cells look like and what share of them.
    Found(String, String, Arc<HashMap<String, Vec<(String, f32)>>>),
    Failed(SharedString),
}

#[derive(Clone, Debug, PartialEq)]
enum Editing {
    Knob(Knob),
    Group(String),
    Subset(String),
    Option(Box<Opt>),
    Export(export::Figure),
}

/// The set of genes being typed, to score the cells for.
struct Scoring {
    genes: Entity<TextInput>,
    name: Entity<TextInput>,
    _typed: [Subscription; 2],
    working: bool,
    error: Option<SharedString>,
}

struct Drag {
    from: Point<Pixels>,
    pan: Point<Pixels>,
    /// Where a map in 3D was seen from, which is turned and not moved.
    turned: Option<(f64, f64)>,
    moved: bool,
}

pub struct Viewer {
    focus: FocusHandle,
    input: Entity<TextInput>,
    _input: Subscription,

    /// What the window is about, which its tabs share. What is known of it is copied into
    /// the fields from `data` to `ranked` by `follow`, whenever it changes.
    set: Entity<Dataset>,
    data: u64,
    origin: Option<String>,
    info: Option<Arc<Info>>,
    revision: u64,
    busy: Option<Busy>,
    params: Params,
    drawn: HashSet<String>,
    suggested: Option<Suggested>,
    passing: Option<usize>,
    hidden: Arc<Vec<String>>,
    ranked: bool,
    code: Option<String>,
    notebook: Arc<Vec<NotebookCell>>,
    plan: Option<Arc<Plan>>,
    sketch: Option<Arc<Sketch>>,
    /// Whether these data were not looked at yet.
    fresh: bool,

    error: Option<SharedString>,
    /// A file just saved, to be shown where it is.
    saved: Option<PathBuf>,

    view: View,
    embedding: Option<String>,
    by: Option<String>,
    /// What the map was coloured by, each a page to turn to.
    pages: Vec<String>,
    grouping: Option<String>,
    genes: Vec<String>,
    chosen: Option<String>,
    /// The group it is compared with. None is all the other cells.
    against: Option<String>,
    /// The group that stands out among the cells.
    lit: Option<String>,
    /// The palette `groups` have their colours of.
    painted_in: String,

    /// What was changed of each plot, by the keys of its options.
    tunes: HashMap<View, Map<String, Value>>,
    /// What can be changed of the plot last drawn, and which that is.
    options: Option<(View, Arc<Vec<Section>>)>,
    /// The same of each plot of the grid.
    panel_options: Arc<Vec<Vec<Section>>>,
    /// The small tab of the panel that was chosen.
    shelf: Shelf,
    /// Whether this is the window's tab for the analysis, and not one for plots.
    pub analysing: bool,
    /// What is read of the analysis in the place of the plot.
    reading: Option<behind::Page>,
    /// Whether the steps are wanted for data that are processed already.
    pub reprocessing: bool,
    /// How far the panel is scrolled.
    side: gpui::ScrollHandle,
    /// The empty cell of the grid a plot is being chosen for.
    filling: Option<usize>,
    /// Whether data were opened that the window has not taken note of.
    pub opened: bool,
    /// A gene or column to be shown on a map in another tab, as the plot here has no place for it,
    /// and the tab that was opened for the one before.
    pub to_map: Option<String>,
    pub map: Option<gpui::WeakEntity<Viewer>>,
    /// The plots of the grid, which of them is being changed, and which was taken out of it
    /// to be shown alone.
    grid: Vec<Look>,
    panel: Option<usize>,
    taken: Option<usize>,

    groups: Arc<Vec<Group>>,
    markers: Option<(Ranked, Arc<Vec<MarkerSet>>)>,
    finding: bool,
    markers_error: Option<SharedString>,
    typing: Typing,
    scoring: Scoring,
    splitting: splits::Splitting,
    ordering: trajectory::Ordering,
    activity: active::Looking,
    choosing: cells::Choosing,
    clustering: clusters::Clustering,
    writing: methods::Writing,
    comparing: compare::Comparing,
    /// The card a subset is made in, and the subset that is about to be deleted.
    making: Option<subsets::Making>,
    /// The table of the samples that are to be one dataset.
    combining: Option<combining::Combining>,
    /// The search for public data.
    public: Option<public::Public>,
    dropping: Option<String>,
    telling: Option<telling::Telling>,
    /// What was shown before turning to a subset, whose name stays until that is there.
    turning: Option<Arc<Info>>,
    /// The card a plot is exported from, and what was chosen in it last.
    exporting: Option<export::Exporting>,
    exported: Option<export::Choice>,

    picture: Option<Picture>,
    /// Pictures no longer shown, to be taken out of the window's memory.
    stale: Vec<Arc<RenderImage>>,
    drawing: Option<Task<()>>,
    /// The part in sight, sharper than the picture, and what it is drawn from.
    detail: Option<closer::Detail>,
    shapes: closer::Shaped,
    closing_in: Option<Task<()>>,
    /// The plot that could not be drawn, and why.
    refused: Option<(String, SharedString)>,
    /// How tall the pills under the plot are, with the dots of the pages.
    pills: Rc<Cell<Pixels>>,
    /// How wide the panel at the left is in this window.
    panel_width: f32,
    /// Where the plot was last painted.
    painted: Rc<Cell<Bounds<Pixels>>>,
    zoom: f32,
    pan: Point<Pixels>,
    drag: Option<Drag>,
    /// Whether a drag on the map draws around cells, the loop being drawn, and the cells in the
    /// last one, with the field for their name.
    picking: bool,
    around: Option<Vec<picking::Place>>,
    picked: Option<picking::Picked>,
    naming: Entity<TextInput>,
    _naming: Subscription,
    resizing: bool,
    /// The size a plot is being dragged to.
    sizing: Option<gpui::Size<f32>>,
    /// Whether the pointer is at the corner that is dragged for it.
    at_corner: bool,
    /// What is under the pointer, by name and value, and where the pointer is.
    hover: Option<(Tip, Point<Pixels>)>,

    open: Option<Dropdown>,
    /// The menu this press closed, so that a press on its own title leaves it closed.
    shut: Option<Dropdown>,
    /// Where in the window the plot was pressed for its menu.
    pressed_at: Point<Pixels>,
    parts: HashSet<Part>,
    editing: Option<(Editing, Entity<TextInput>, Subscription)>,
    hits: Vec<Hit>,
    highlight: usize,
    listing: bool,
    adding: Option<adding::Adding>,
    mark: [Arc<gpui::Image>; 2],
    dialog: Option<Task<()>>,
}

/// What a sample is, and how much is downloaded for it if it is not here yet.
fn told(sample: &dataset::Sample) -> String {
    if sample.path().exists() {
        sample.note.into()
    } else {
        format!("{} · {} MB", sample.note, sample.megabytes)
    }
}

impl Viewer {
    pub fn new(set: Entity<Dataset>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Open a file, or type its path", cx));
        let _input = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Changed => this.typed(cx),
            InputEvent::Submit => this.submit(window, cx),
            InputEvent::Cancel => {
                this.listing = false;
                window.focus(&this.focus);
                cx.notify();
            }
            InputEvent::Up => this.step_hit(-1, cx),
            InputEvent::Down => this.step_hit(1, cx),
        });
        let naming = cx.new(|cx| TextInput::new("Name, if you like", cx));
        let _naming = cx.subscribe_in(&naming, window, |this, _, event, window, cx| match event {
            InputEvent::Submit => {
                this.keep_picked(cx);
                window.focus(&this.focus);
            }
            InputEvent::Cancel => {
                this.stop_picking(cx);
                window.focus(&this.focus);
            }
            _ => {}
        });
        let fields = ["Genes, such as CD3D CD3E IL32", "Name, if you like"]
            .map(|hint| cx.new(|cx| TextInput::new(hint, cx)));
        let _typed = fields.each_ref().map(|field| {
            cx.subscribe_in(field, window, |this, _, event, window, cx| match event {
                InputEvent::Submit => {
                    this.score_typed(cx);
                    window.focus(&this.focus);
                }
                InputEvent::Cancel => window.focus(&this.focus),
                _ => {}
            })
        });
        let [genes, name] = fields;
        let scoring = Scoring {
            genes,
            name,
            _typed,
            working: false,
            error: None,
        };
        // Every tab follows the settings, whichever of them they are changed in.
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        cx.observe(&set, |this, _, cx| this.follow(cx)).detach();
        cx.subscribe(&set, |this, _, _: &Lost, _| {
            this.error = Some("The engine stopped. Open the file again to go on.".into());
        })
        .detach();
        // A closed tab lets go of its picture.
        cx.on_release_in(window, |this, window, _| {
            this.drop_picture();
            for image in this.stale.drain(..) {
                let _ = window.drop_image(image);
            }
        })
        .detach();
        let mark = |bytes: &[u8]| {
            Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                bytes.to_vec(),
            ))
        };
        let mut this = Viewer {
            focus: cx.focus_handle(),
            input,
            _input,
            set,
            data: 0,
            origin: None,
            info: None,
            revision: 0,
            busy: None,
            params: Params::default(),
            drawn: HashSet::new(),
            suggested: None,
            passing: None,
            hidden: Arc::default(),
            ranked: false,
            code: None,
            notebook: Arc::default(),
            plan: None,
            sketch: None,
            fresh: true,
            error: None,
            saved: None,
            view: View::Embedding,
            embedding: None,
            by: None,
            pages: Vec::new(),
            grouping: None,
            genes: Vec::new(),
            chosen: None,
            against: None,
            lit: None,
            painted_in: String::new(),
            tunes: HashMap::new(),
            options: None,
            panel_options: Arc::default(),
            analysing: false,
            opened: false,
            to_map: None,
            map: None,
            reading: None,
            reprocessing: false,
            shelf: Shelf::default(),
            filling: None,
            grid: Vec::new(),
            panel: None,
            taken: None,
            groups: Arc::default(),
            markers: None,
            finding: false,
            markers_error: None,
            typing: Typing::No,
            scoring,
            splitting: Default::default(),
            ordering: Default::default(),
            activity: Default::default(),
            choosing: Default::default(),
            clustering: Default::default(),
            writing: Default::default(),
            comparing: Default::default(),
            making: None,
            combining: None,
            public: None,
            dropping: None,
            telling: None,
            turning: None,
            exporting: None,
            exported: None,
            picture: None,
            stale: Vec::new(),
            drawing: None,
            detail: None,
            shapes: None,
            closing_in: None,
            refused: None,
            pills: Rc::default(),
            panel_width: theme::SIDE_WIDTH,
            painted: Rc::default(),
            zoom: 1.,
            pan: Point::default(),
            drag: None,
            picking: false,
            around: None,
            picked: None,
            naming,
            _naming,
            resizing: false,
            sizing: None,
            at_corner: false,
            hover: None,
            open: None,
            shut: None,
            pressed_at: Point::default(),
            parts: HashSet::from([Part::Groups, Part::Genes]),
            side: gpui::ScrollHandle::new(),
            editing: None,
            hits: Vec::new(),
            highlight: 0,
            listing: false,
            adding: None,
            mark: [
                mark(include_bytes!("../../assets/mark.png")),
                mark(include_bytes!("../../assets/mark-dark.png")),
            ],
            dialog: None,
        };
        this.follow(cx);
        this
    }

    /// A tab beside this one: the same cells, coloured and grouped the same way.
    pub fn like(&mut self, other: &Viewer, cx: &mut Context<Self>) {
        self.embedding = other.embedding.clone();
        self.by = other.by.clone();
        self.grouping = other.grouping.clone();
        self.genes = other.genes.clone();
        self.chosen = other.chosen.clone();
        self.against = other.against.clone();
        self.parts = other.parts.clone();
        if !self.can_show(self.view) {
            self.show(other.view, cx);
        }
        self.regroup(cx);
    }

    /// Takes a copy of what is known of the data, and keeps of the look what still makes
    /// sense with them.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let known: Known = self.set.read(cx).known().clone();
        let other = known.data != self.data;
        let changed = known.revision != self.revision;
        let analysed = |info: &Option<Arc<Info>>| info.as_ref().is_some_and(|i| i.analysed);
        if analysed(&known.info) && !analysed(&self.info) {
            self.parts.extend([Part::Groups, Part::Genes]);
            // Nothing in groups is shown yet that would change under the user, who wants the
            // clusters now.
            if self.is_empty() || self.view == View::Quality {
                (self.by, self.grouping) = (None, None);
            }
            // Only the cells' quality could be shown until now.
            if self.view == View::Quality {
                self.view = View::Embedding;
            }
        }
        if known.busy.is_some() && self.busy.is_none() {
            (self.open, self.hover) = (None, None);
            (self.error, self.saved) = (None, None);
            self.forget_export();
        }
        if let (false, Some(old), Some(new)) = (other, &self.info, &known.info) {
            // Without its names a group is shown as it was found, and not by names in another
            // column, which can be those that came with the file.
            for shown in [&mut self.by, &mut self.grouping].into_iter().flatten() {
                if let (Some(of), None) = (old.named_of(shown), new.kind(shown)) {
                    *shown = of.clone();
                }
            }
        }
        // Clusters found anew are others, whatever they are called.
        if other || changed && self.busy.is_some() {
            self.typing = Typing::No;
            self.activity.forget();
        }
        Known {
            data: self.data,
            origin: self.origin,
            info: self.info,
            revision: self.revision,
            busy: self.busy,
            params: self.params,
            drawn: self.drawn,
            suggested: self.suggested,
            passing: self.passing,
            hidden: self.hidden,
            ranked: self.ranked,
            code: self.code,
            notebook: self.notebook,
            plan: self.plan,
            sketch: self.sketch,
        } = known;
        if self.info.is_some() || self.busy.is_none() {
            self.turning = None;
        }
        if other {
            self.drawing = None;
            self.closing_in = None;
            self.drop_picture();
            self.refused = None;
            self.markers = None;
            self.finding = false;
            (self.scoring.working, self.scoring.error) = (false, None);
            self.splitting = Default::default();
            self.ordering = Default::default();
            self.activity = Default::default();
            self.choosing = Default::default();
            self.clustering = Default::default();
            self.writing = Default::default();
            self.comparing = Default::default();
            self.markers_error = None;
            self.groups = Arc::default();
            (self.editing, self.making, self.dropping) = (None, None, None);
            self.options = None;
            (self.panel, self.taken) = (None, None);
            self.reset_zoom();
            self.input.update(cx, |i, cx| i.set_text("", cx));
            self.fresh = true;
        }
        if changed {
            // An analysis was run, to be looked at. Before that there is no map, and the first
            // step is what there is to do.
            let info = self.info.as_ref();
            let first = info.is_some_and(|i| i.has_counts && i.embeddings.is_empty());
            self.choosing.forget();
            self.reading = match self.reading {
                Some(behind::Page::Clusters) if self.clustering.staying => self.reading,
                // The other run, or a new one, is compared there as well.
                Some(behind::Page::Compare) if info.is_some_and(|i| i.can_compare) => self.reading,
                _ => (self.analysing && first).then_some(behind::Page::Cells),
            };
            self.clustering.forget();
        }
        if changed {
            (self.around, self.picked) = (None, None);
        }
        if changed && self.info.is_some() {
            self.settle(cx);
        }
        cx.notify();
    }

    // -- for the window --------------------------------------------------------------

    /// What the tab shows, or what is being opened.
    pub fn title(&self, cx: &App) -> SharedString {
        match (&self.info, &self.origin) {
            (Some(_), _) if self.analysing => "Analysis".into(),
            (Some(_), _) if self.is_empty() => "New tab".into(),
            (Some(_), _) if self.view == View::Grid => {
                match self.grid.iter().filter(|l| l.view != View::Blank).count() {
                    0 => "Grid".into(),
                    n => format!("Grid of {n}").into(),
                }
            }
            (Some(_), _) => grid::look_name(&self.look(cx)).into(),
            (None, Some(origin)) => origin_name(origin).into(),
            _ => "No data".into(),
        }
    }

    /// The picture of what the tab shows.
    pub fn icon(&self) -> &'static str {
        match &self.embedding {
            _ if self.is_empty() => "new",
            Some(name) if self.view == View::Embedding => grid::map_icon(name),
            _ => self.view.key(),
        }
    }

    /// Makes the tab an empty one, where a plot is to be chosen.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.view = View::Grid;
        self.grid.clear();
        cx.notify();
    }

    /// Asks which plot to have beside what is there.
    pub fn add_a_plot(&mut self, cx: &mut Context<Self>) {
        if !self.analysing && !self.is_empty() {
            self.open = Some(Dropdown::AddPlot);
            self.filling = None;
            cx.notify();
        }
    }

    /// Whether something runs, and how far it is where that is known.
    pub fn activity(&self) -> Option<Option<f32>> {
        self.busy.as_ref().map(|b| b.progress.fraction)
    }

    /// What is being done, for the tip of the tab.
    pub fn doing(&self) -> Option<SharedString> {
        let busy = self.busy.as_ref()?;
        let text = &busy.progress.text;
        let said = if text.is_empty() { &busy.title } else { text };
        Some(clip(said, 40).into())
    }

    /// Whether there are data to do something with, and nothing being done.
    pub fn is_ready(&self) -> bool {
        self.info.is_some() && self.busy.is_none()
    }

    pub fn is_blank(&self) -> bool {
        self.origin.is_none()
    }

    /// What it takes to open the tab again as it is.
    pub fn session(&self) -> Value {
        json!({
            "view": self.view.key(),
            "embedding": self.embedding,
            "by": self.by,
            "pages": self.pages,
            "group": self.grouping,
            "chosen": self.chosen,
            "against": self.against,
            "genes": self.genes,
            "tunes": self.tunes.iter().map(|(v, t)| (v.key().to_string(), json!(t)))
                .collect::<Map<_, _>>(),
            "grid": self.grid,
            "lit": self.lit,
            "reading": self.reading.map(behind::Page::key),
            "shelf": self.shelf.name(),
            "reprocessing": self.reprocessing,
        })
    }

    pub fn restore(&mut self, from: &Value, cx: &mut Context<Self>) {
        let text = |k: &str| from[k].as_str().map(str::to_string);
        self.view = text("view")
            .and_then(|v| View::from_key(&v))
            .unwrap_or(View::Embedding);
        self.embedding = text("embedding");
        self.by = text("by");
        self.grouping = text("group");
        self.chosen = text("chosen");
        self.against = text("against");
        let names = |k: &str| -> Vec<String> {
            let all = from[k].as_array().into_iter().flatten();
            all.filter_map(|g| g.as_str().map(str::to_string)).collect()
        };
        self.genes = names("genes");
        self.pages = names("pages");
        self.tunes = from["tunes"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(view, tune)| Some((View::from_key(view)?, tune.as_object()?.clone())))
            .collect();
        // One this version does not know leaves the others.
        self.grid = from["grid"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|look| serde_json::from_value(look.clone()).ok())
            .collect();
        if self.info.is_some() {
            self.settle(cx);
        }
        self.lit = text("lit");
        self.reading = text("reading").and_then(|key| behind::Page::from_key(&key));
        self.reprocessing = from["reprocessing"] == true;
        self.shelf = text("shelf")
            .and_then(|name| Shelf::from_name(&name))
            .unwrap_or_default();
        cx.notify();
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.input.read(cx).focus_handle(cx));
        self.offer_genes(cx);
    }

    // -- talking to the engine -------------------------------------------------------

    /// Asks something that is answered soon, and does not keep the tab waiting. An
    /// answer about a file no longer open is dropped.
    fn ask(
        &mut self,
        op: &str,
        with: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<Value, Failure>, &mut Context<Self>) + 'static,
    ) -> Task<()> {
        let data = self.data;
        let (_, answers) = engine::shared().ask(data, op, with);
        cx.spawn(async move |this, cx| {
            let Some(result) = dataset::answer(answers).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.data != data {
                    return;
                }
                if matches!(&result, Err(f) if f.gone) {
                    this.set.update(cx, |set, cx| set.lost(cx));
                }
                then(this, result, cx);
                cx.notify();
            });
        })
    }

    /// The small questions, left to run until answered.
    fn ask_soon(
        &mut self,
        op: &str,
        with: Value,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Result<Value, Failure>, &mut Context<Self>) + 'static,
    ) {
        self.ask(op, with, cx, then).detach();
    }

    /// What follows once the data were worked on for this tab: the others only hear of it.
    fn then(
        cx: &Context<Self>,
        done: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl FnOnce(Result<(), Failure>, &mut App) + 'static {
        let this = cx.weak_entity();
        move |result, cx| {
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => done(this, cx),
                    Err(f) if f.stopped || f.gone => {}
                    Err(f) => this.error = Some(f.error.into()),
                }
                cx.notify();
            });
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.set.update(cx, |set, cx| set.stop(cx));
    }

    // -- opening ---------------------------------------------------------------------

    /// Opens a file in place of the one the window has. Every tab then shows of it what it
    /// showed of the last, as far as there is. One that another window has is shown there.
    pub fn reopen(&mut self, origin: &str, cx: &mut Context<Self>) {
        self.open = None;
        if bring_forward(origin, Some(&self.set), cx) {
            return cx.notify();
        }
        let then = Self::then(cx, |_, _| {});
        let opened = self.set.update(cx, |set, cx| set.open(origin, cx, then));
        if let Err(why) = opened {
            self.error = Some(why.into());
        }
        cx.notify();
    }

    pub fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let path = std::path::absolute(&path).unwrap_or(path);
        self.reopen(&path.to_string_lossy(), cx)
    }

    /// Keeps of the look what still makes sense with the data.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let Some(info) = self.info.clone() else {
            return;
        };
        let known = |c: &Option<String>| c.as_ref().is_some_and(|c| info.kind(c).is_some());
        let genes: HashSet<&String> = info.genes.iter().collect();
        self.genes.retain(|g| genes.contains(g));
        self.pages
            .retain(|p| genes.contains(p) || info.kind(p).is_some());
        if !known(&self.by) && !self.by.as_ref().is_some_and(|g| genes.contains(g)) {
            self.by = info.best_grouping();
        }
        if !known(&self.grouping) {
            self.grouping = info.best_grouping();
        }
        if !self
            .embedding
            .as_ref()
            .is_some_and(|e| info.embeddings.contains(e))
        {
            self.embedding = info.embeddings.first().cloned();
        }
        self.lit = None;
        self.check_palettes(cx);
        // A grid is of groups mostly, which there are none of before the analysis.
        let grid = self.view == View::Grid && (!self.fresh || self.grouping.is_some());
        if !self.can_show(self.view) && !grid {
            self.view = Some(View::Quality)
                .filter(|v| self.can_show(*v))
                .or_else(|| View::all().find(|v| self.can_show(*v)))
                .unwrap_or(View::Embedding);
        }
        self.markers = None;
        self.markers_error = None;
        if std::mem::take(&mut self.fresh) {
            self.parts = HashSet::from([Part::Groups, Part::Genes]);
            let first = self.info.as_deref().and_then(Self::first_step);
            self.open_step(first);
            self.opened = true;
        }
        let hint = "Search genes or columns";
        self.input
            .update(cx, |input, cx| input.set_placeholder(hint, cx));
        self.regroup(cx);
        cx.notify();
    }

    fn can_show(&self, view: View) -> bool {
        self.info.is_some() && self.why_not(view).is_none()
    }

    /// What keeps a plot from being drawn of the data as they are.
    fn why_not(&self, view: View) -> Option<&'static str> {
        const FIRST: &str = "Run the analysis first";
        let info = self.info.as_ref()?;
        let can = match view {
            _ if view.on_cells() => !info.embeddings.is_empty(),
            View::Quality | View::Scatter | View::Highest => {
                return (!info.has_counts).then_some("Needs raw counts, and this file has none")
            }
            View::Elbow | View::Variable => info.analysed,
            View::Grid => return self.grid.is_empty().then_some("Add plots to it first"),
            View::Conditions | View::Shares => return self.no_samples(view, info),
            // Statistics of raw counts would mean nothing.
            View::Volcano | View::Markers => self.grouping.is_some() && info.layer_kind == "log",
            _ => self.grouping.is_some(),
        };
        (!can).then_some(FIRST)
    }

    /// What the data lack for a plot that compares samples.
    fn no_samples(&self, view: View, info: &Info) -> Option<&'static str> {
        if view == View::Conditions && !info.has_counts {
            return Some("Needs raw counts");
        }
        // The engine takes no more than these for samples, nor for their conditions.
        let columns = info.batches.iter();
        let columns = columns.filter(|c| info.kind(c) == Some(Kind::Groups));
        let (all, left) = columns.fold((0, 0), |(all, left), c| {
            (
                all + 1,
                left + usize::from(Some(c) != self.grouping.as_ref()),
            )
        });
        let needed = if view == View::Conditions { 2 } else { 1 };
        match all {
            0 => Some("Needs a column of samples"),
            n if n < needed => Some("Needs a column of conditions"),
            _ if self.grouping.is_none() => Some("Run the analysis first"),
            // The samples themselves are the groups now.
            _ if left < needed && !info.analysed => Some("Run the analysis first"),
            _ if left < needed => Some("Group by clusters first"),
            _ => None,
        }
    }

    /// The colours of the groups in the panel: those of the plot beside it.
    fn palette_shown(&self, cx: &App) -> String {
        if self.view == View::Grid {
            return cx.global::<Settings>().palette.clone();
        }
        self.colors_now(true, cx).0
    }

    /// Fetches the groups the cells are split into, with their sizes and colours.
    fn regroup(&mut self, cx: &mut Context<Self>) {
        self.painted_in = self.palette_shown(cx);
        let Some(column) = self.grouping.clone() else {
            self.groups = Arc::default();
            return;
        };
        self.ask_about_picked(cx);
        let with = json!({ "column": column, "palette": self.painted_in });
        self.ask_soon("groups", with, cx, move |this, value, _| {
            if this.grouping.as_ref() != Some(&column) {
                return;
            }
            let groups: Vec<Group> = value
                .ok()
                .and_then(|mut v| serde_json::from_value(v["groups"].take()).ok())
                .unwrap_or_default();
            if !groups.iter().any(|g| Some(&g.name) == this.chosen.as_ref()) {
                this.chosen = groups.first().map(|g| g.name.clone());
            }
            if !groups
                .iter()
                .any(|g| Some(&g.name) == this.against.as_ref())
                || this.against == this.chosen
            {
                this.against = None;
            }
            this.groups = Arc::new(groups);
        });
    }

    /// Puts a group in the volcano plot. The one it was compared with changes places with it.
    fn compare(&mut self, name: String) {
        if self.against.as_ref() == Some(&name) {
            self.against = self.chosen.take();
        }
        self.chosen = Some(name);
    }

    pub fn prompt_open(&mut self, folders: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        // Only a Mac's dialog can offer both files and folders.
        let both = cfg!(target_os = "macos");
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: !folders || both,
            directories: folders || both,
            multiple: true,
            prompt: Some("Open".into()),
        });
        self.dialog = Some(cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await {
                let _ = this.update_in(cx, |this, window, cx| this.take_paths(paths, window, cx));
            }
        }));
        cx.notify();
    }

    /// Opens a file. Several are samples to be combined, as is one more while their table is there.
    pub fn take_paths(
        &mut self,
        mut paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match paths.len() {
            0 => {}
            1 if self.combining.is_none() => self.open_path(paths.remove(0), cx),
            _ => self.combine_files(paths, window, cx),
        }
    }

    /// Asks for the files of samples to combine.
    fn prompt_combine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: cfg!(target_os = "macos"),
            multiple: true,
            prompt: Some("Add".into()),
        });
        self.dialog = Some(cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await {
                let _ =
                    this.update_in(cx, |this, window, cx| this.combine_files(paths, window, cx));
            }
        }));
        cx.notify();
    }

    // -- analysis --------------------------------------------------------------------

    pub fn analyse(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let then = Self::then(cx, Self::after_analysis);
        self.set.update(cx, |set, cx| set.analyse(cx, then));
    }

    fn cluster(&mut self, cx: &mut Context<Self>) {
        if !self.can_cluster() {
            return;
        }
        self.finish_editing(cx);
        let then = Self::then(cx, Self::after_analysis);
        self.set.update(cx, |set, cx| set.cluster(cx, then));
    }

    /// Adds a t-SNE to the analysis, and then does what it was wanted for.
    fn make_tsne(
        &mut self,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.finish_editing(cx);
        let then = Self::then(cx, then);
        self.set.update(cx, |set, cx| set.add_tsne(cx, then));
    }

    /// Shows what was found, in the tab it was asked for in. The others stay as they are.
    fn after_analysis(&mut self, cx: &mut Context<Self>) {
        self.by = Some("leiden".into());
        self.grouping = self.by.clone();
        self.embedding = Some("X_umap".into());
        self.view = View::Embedding;
        self.reset_zoom();
        self.settle(cx);
    }

    fn can_cluster(&self) -> bool {
        self.info.as_ref().is_some_and(|i| i.analysed)
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        let then = Self::then(cx, |_, _| {});
        self.set.update(cx, |set, cx| set.forget(cx, then));
    }

    fn bring_back(&mut self, cx: &mut Context<Self>) {
        let then = Self::then(cx, |_, _| {});
        self.set.update(cx, |set, cx| set.bring_back(cx, then));
    }

    fn turn(&mut self, knob: Knob, up: bool, cx: &mut Context<Self>) {
        let mut params = self.params.clone();
        knob.step(&mut params, up);
        self.set_params(params, cx);
    }

    fn set_params(&mut self, params: Params, cx: &mut Context<Self>) {
        self.set.update(cx, |set, cx| set.set_params(params, cx));
    }

    fn use_suggested(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &self.suggested {
            // What there is nothing to suggest for stays as it is.
            let params = Params {
                max_genes: s.max_genes.or(self.params.max_genes),
                max_mito: s.max_mito.or(self.params.max_mito),
                ..self.params.clone()
            };
            self.set_params(params, cx);
        }
    }

    fn find_markers(&mut self, cx: &mut Context<Self>) {
        let Some(column) = self.grouping.clone() else {
            return;
        };
        let ranked = (column, cx.global::<Settings>().test.clone());
        if self.finding || self.markers.as_ref().is_some_and(|(r, _)| *r == ranked) {
            return;
        }
        self.finding = true;
        self.markers_error = None;
        let with = json!({ "column": ranked.0, "test": ranked.1 });
        self.ask_soon("markers", with, cx, move |this, value, cx| {
            this.finding = false;
            if this.grouping.as_ref() != Some(&ranked.0) {
                return;
            }
            if cx.global::<Settings>().test != ranked.1 {
                // Another test was chosen meanwhile.
                return this.find_markers(cx);
            }
            match value {
                Ok(mut v) => {
                    let sets = serde_json::from_value(v["markers"].take()).unwrap_or_default();
                    this.markers = Some((ranked, Arc::new(sets)));
                }
                Err(f) => this.markers_error = Some(f.error.into()),
            }
        });
        cx.notify();
    }

    /// The column of the clusters shown, also where they are shown by the names given them.
    fn clusters(&self) -> Option<String> {
        let shown = self.grouping.clone()?;
        let named = self.info.as_ref()?.named_of(&shown);
        named.cloned().or(Some(shown))
    }

    /// Asks which tissue the cells are from, under the groups, with their map beside it.
    pub fn ask_for_tissue(&mut self, cx: &mut Context<Self>) {
        self.parts.insert(Part::Groups);
        if self.can_show(View::Embedding) {
            self.show(View::Embedding, cx);
        }
        self.open = Some(Dropdown::Tissue);
        cx.notify();
    }

    /// Asks what cell types of a tissue the groups look like. Its model is downloaded only
    /// when `fetch`.
    fn suggest_types(&mut self, tissue: String, fetch: bool, cx: &mut Context<Self>) {
        let Some(column) = self.clusters().filter(|_| self.typing != Typing::Working) else {
            return;
        };
        self.typing = Typing::Working;
        let with = json!({ "column": column, "tissue": tissue, "fetch": fetch });
        self.ask_soon("suggest_types", with, cx, move |this, value, _| {
            // The clusters may be others by now.
            if this.typing != Typing::Working {
                return;
            }
            this.typing = match value {
                Ok(v) if v["missing"] == true => Typing::Asking(tissue),
                Ok(mut v) => match serde_json::from_value(v["types"].take()) {
                    Ok(types) => Typing::Found(tissue, column, Arc::new(types)),
                    Err(e) => {
                        Typing::Failed(format!("The engine said something unexpected: {e}").into())
                    }
                },
                Err(f) => Typing::Failed(f.error.into()),
            };
        });
        cx.notify();
    }

    /// What the cells of a group look like, while that is shown.
    fn types_of(&self, group: &str) -> Option<&[(String, f32)]> {
        match &self.typing {
            Typing::Found(_, column, types) if self.clusters().as_ref() == Some(column) => types
                .get(group)
                .map(Vec::as_slice)
                .filter(|t| !t.is_empty()),
            _ => None,
        }
    }

    /// The types that more than half the cells of a group look like, for groups without a name.
    fn likely_types(&self) -> Vec<(String, String)> {
        let likely = self.groups.iter().filter_map(|g| {
            let (label, share) = self.types_of(&g.name)?.first()?;
            (*share > 0.5).then(|| (g.name.clone(), label.clone()))
        });
        likely.collect()
    }

    /// Gives groups another name. The names are kept in a column of their own, and the
    /// clusters stay as they were found.
    fn rename(&mut self, called: &[(String, String)], cx: &mut Context<Self>) {
        let (Some(info), Some(shown)) = (self.info.clone(), self.grouping.clone()) else {
            return;
        };
        let called: BTreeMap<&str, &str> = called
            .iter()
            .map(|(group, name)| (group.as_str(), name.trim()))
            .filter(|(group, name)| group != name)
            .collect();
        if called.is_empty() {
            return;
        }
        if info.picked.as_ref() == Some(&shown) || info.splits.contains_key(&shown) {
            // Drawn on the map, or split: the group itself is called that. Without a name, one
            // that was drawn is taken away and one that was split has the name it had.
            let with = json!({ "column": shown, "names": called });
            return self.ask_soon("name", with, cx, |this, value, cx| {
                let done = value.map_err(|f| f.error);
                let done = done.and_then(|v| this.set.update(cx, |set, cx| set.named(v, cx)));
                this.error = done.err().map(Into::into);
            });
        }
        // Named already: whatever is called this is called that from now on.
        let column = info.named_of(&shown).cloned().unwrap_or(shown);
        let mut names = info.names.get(&column).cloned().unwrap_or_default();
        let mut hit = HashSet::new();
        for given in names.values_mut() {
            if let Some((group, name)) = called.get_key_value(given.as_str()) {
                hit.insert(*group);
                *given = name.to_string();
            }
        }
        for (group, name) in called.iter().filter(|(group, _)| !hit.contains(*group)) {
            names.insert(group.to_string(), name.to_string());
        }
        names.retain(|k, v| !v.is_empty() && k != v);
        let with = json!({ "column": column, "names": names });
        self.ask_soon("name", with, cx, move |this, value, cx| match value {
            Ok(value) => {
                let next = value["named"][&column].as_str().unwrap_or(&column);
                let next = next.to_string();
                if this.by == this.grouping {
                    this.by = Some(next.clone());
                }
                this.grouping = Some(next);
                if let Err(why) = this.set.update(cx, |set, cx| set.named(value, cx)) {
                    this.error = Some(why.into());
                }
            }
            Err(f) => this.error = Some(f.error.into()),
        });
    }

    // -- choosing what to see --------------------------------------------------------

    pub fn show(&mut self, view: View, cx: &mut Context<Self>) {
        if self.info.is_none() || self.busy.is_some() {
            return;
        }
        self.open = None;
        self.reading = None;
        // Pressing it is a question why it is pale.
        self.error = self
            .why_not(view)
            .filter(|_| view != View::Grid)
            .map(|why| format!("{}: {why}", view.label()).into());
        if self.error.is_some() {
            return cx.notify();
        }
        if view == View::Grid {
            // Looking at the grid again leaves it as it was.
            self.taken = None;
        }
        if self.view != view {
            (self.around, self.picked) = (None, None);
            self.view = view;
            self.editing = None;
            self.reset_zoom();
        }
        cx.notify();
    }

    fn show_embedding(&mut self, name: String, cx: &mut Context<Self>) {
        (self.around, self.picked) = (None, None);
        self.embedding = Some(name);
        self.reset_zoom();
        self.show(View::Embedding, cx);
    }

    pub fn color_by(&mut self, column: String, cx: &mut Context<Self>) {
        let grouping = self
            .info
            .as_ref()
            .is_some_and(|i| i.kind(&column) == Some(Kind::Groups));
        self.by = Some(column.clone());
        self.lit = None;
        self.open = None;
        if grouping {
            self.group_by(column, cx);
        }
        cx.notify();
    }

    /// Colours the cells by a column, on a map unless the plot shown takes it.
    fn show_column(&mut self, column: String, cx: &mut Context<Self>) {
        self.reading = None;
        if self.view != View::Embedding && !self.view.is_spread() {
            if self.is_kept() {
                self.to_map = Some(column);
                return cx.notify();
            }
            self.show(View::Embedding, cx);
        }
        self.color_by(column, cx)
    }

    #[cfg(test)]
    pub fn choose_column(&mut self, column: &str, cx: &mut Context<Self>) {
        self.show_column(column.into(), cx)
    }

    /// Whether the plot stays when a map is asked for. In the analysis the plots are looked at one
    /// after another, and an empty tab has none.
    fn is_kept(&self) -> bool {
        !self.analysing && !self.is_empty() && self.can_show(View::Embedding)
    }

    /// Whether a gene has a place in the plot shown.
    fn has_room_for_genes(&self) -> bool {
        self.view.takes_genes() || [View::Embedding, View::Grid].contains(&self.view)
    }

    /// What a press on a gene does.
    fn gene_tip(&self) -> &'static str {
        if !self.has_room_for_genes() && self.is_kept() {
            "Show this gene on a map in another tab"
        } else if self.view == View::Embedding {
            "Colour by this gene"
        } else {
            "Add this gene"
        }
    }

    /// What a press on a column or a score does.
    fn column_tip(&self, here: &'static str) -> &'static str {
        if self.view != View::Embedding && !self.view.is_spread() && self.is_kept() {
            "Show on a map in another tab"
        } else {
            here
        }
    }

    /// Shows a gene or a column on the map of this tab.
    pub fn map_of(&mut self, name: String, cx: &mut Context<Self>) {
        self.show(View::Embedding, cx);
        if self.info.as_ref().is_some_and(|i| i.kind(&name).is_some()) {
            self.color_by(name, cx)
        } else {
            self.choose_gene(&name, cx)
        }
    }

    /// Whether it shows a map alone.
    pub fn is_map(&self) -> bool {
        self.view == View::Embedding
    }

    fn group_by(&mut self, column: String, cx: &mut Context<Self>) {
        self.open = None;
        if self.grouping.as_ref() != Some(&column) {
            self.grouping = Some(column);
            self.lit = None;
            self.markers = None;
            self.markers_error = None;
            self.chosen = None;
            self.against = None;
            self.regroup(cx);
        }
        cx.notify();
    }

    /// Shows a gene: on the cells, and among the genes of the plots that take many.
    pub fn choose_gene(&mut self, gene: &str, cx: &mut Context<Self>) {
        self.reading = None;
        if self.gene_for_panel(gene) {
            return cx.notify();
        }
        if !self.has_room_for_genes() && self.is_kept() {
            self.to_map = Some(gene.to_string());
            return cx.notify();
        }
        self.by = Some(gene.to_string());
        if !self.genes.iter().any(|g| g == gene) {
            if self.genes.len() == MANY_GENES {
                self.genes.remove(0);
            }
            self.genes.push(gene.to_string());
        }
        if !self.has_room_for_genes() {
            let to = [View::Embedding, View::Violin]
                .into_iter()
                .find(|v| self.can_show(*v));
            if let Some(to) = to {
                self.show(to, cx);
            }
        }
        cx.notify();
    }

    fn drop_gene(&mut self, gene: &str, cx: &mut Context<Self>) {
        self.pages.retain(|p| p != gene);
        self.genes.retain(|g| g != gene);
        cx.notify();
    }

    pub fn change_settings(&mut self, cx: &mut Context<Self>, with: impl FnOnce(&mut Settings)) {
        settings::change(cx, with);
        self.open = None;
        cx.notify();
    }

    /// Puts the settings right where they name a palette there is not.
    fn check_palettes(&self, cx: &mut Context<Self>) {
        let Some(info) = &self.info else { return };
        let s = cx.global::<Settings>();
        let palette = palette_key(&info.palettes.groups, &s.palette);
        let ramp = palette_key(&info.palettes.numbers, &s.ramp);
        if (&palette, &ramp) != (&s.palette, &s.ramp) {
            settings::change(cx, |s| (s.palette, s.ramp) = (palette, ramp));
        }
    }

    /// What the cells are coloured by: groups or numbers, as a gene is.
    fn by_kind(&self) -> Option<Kind> {
        let by = self.by.as_ref()?;
        Some(self.info.as_ref()?.kind(by).unwrap_or(Kind::Numbers))
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().to_string();
        self.hits = match &self.info {
            Some(info) if text.trim().is_empty() => suggest(info, &self.genes, 40)
                .into_iter()
                .map(Hit::Gene)
                .collect(),
            Some(info) => search(info, &text, 40),
            None => Vec::new(),
        };
        self.highlight = 0;
        cx.notify();
    }

    /// Opens the search, with the genes that vary most for want of a name to look for.
    fn offer_genes(&mut self, cx: &mut Context<Self>) {
        self.typed(cx);
        self.listing = self.info.is_some();
    }

    fn step_hit(&mut self, by: isize, cx: &mut Context<Self>) {
        if !self.hits.is_empty() {
            let n = self.hits.len() as isize;
            self.highlight = (self.highlight as isize + by).rem_euclid(n) as usize;
            cx.notify();
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_string();
        if text.is_empty() {
            if self.info.is_none() {
                self.prompt_open(false, window, cx);
            } else if self.listing {
                self.pick_hit(self.highlight, cx);
            }
            return;
        }
        if self.info.is_none() || looks_like_path(&text) {
            self.listing = false;
            return self.open_path(expand(&text), cx);
        }
        self.pick_hit(self.highlight, cx);
    }

    fn pick_hit(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(i).cloned() else {
            return;
        };
        match hit {
            Hit::Gene(gene) => self.choose_gene(&gene, cx),
            Hit::Column(column) => {
                if self.view == View::Grid {
                    self.color_by(column, cx);
                } else {
                    self.show_column(column, cx);
                }
            }
        }
        self.input.update(cx, |i, cx| i.set_text("", cx));
        self.listing = false;
    }

    fn edit(&mut self, what: Editing, window: &mut Window, cx: &mut Context<Self>) {
        let text = match &what {
            Editing::Knob(knob) => match knob.get(&self.params) {
                Some(v) => v.to_string(),
                None => String::new(),
            },
            Editing::Group(name) => name.clone(),
            Editing::Subset(id) => {
                let subsets = self.info.iter().flat_map(|i| &i.subsets);
                let of = subsets.into_iter().find(|s| s.id == *id);
                of.map(|s| s.name.clone()).unwrap_or_default()
            }
            Editing::Option(o) => match self.tuned(o) {
                Value::Null => String::new(),
                value => o.show(value),
            },
            Editing::Export(figure) => self.export_figure(*figure),
        };
        let field = cx.new(|cx| {
            let mut field = TextInput::new("", cx);
            field.set_text(text, cx);
            field.select_everything(cx);
            field
        });
        let watch = cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
            InputEvent::Submit => {
                this.finish_editing(cx);
                window.focus(&this.focus);
            }
            InputEvent::Cancel => {
                this.editing = None;
                window.focus(&this.focus);
                cx.notify();
            }
            _ => {}
        });
        let focus = field.read(cx).focus_handle(cx);
        window.focus(&focus);
        if matches!(what, Editing::Option(_) | Editing::Export(_)) {
            // A title is done with a press anywhere else, as with Enter.
            let this = cx.entity().downgrade();
            let id = field.entity_id();
            window
                .on_focus_out(&focus, cx, move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        if this.editing.as_ref().is_some_and(|e| e.1.entity_id() == id) {
                            this.finish_editing(cx);
                        }
                    });
                })
                .detach();
        }
        self.editing = Some((what, field, watch));
        cx.notify();
    }

    /// Takes what was typed over a figure or a name.
    fn finish_editing(&mut self, cx: &mut Context<Self>) {
        let Some((what, field, _)) = self.editing.take() else {
            return;
        };
        let text = field.read(cx).text().trim().to_string();
        match what {
            Editing::Knob(knob) => {
                let value = knob.read(&text);
                // Emptied, a cutoff is off; anything else unreadable changes nothing.
                if value.is_some() || text.is_empty() || text == "off" {
                    let mut params = self.params.clone();
                    knob.set(&mut params, value);
                    self.set_params(params, cx);
                }
            }
            Editing::Group(name) => self.rename(&[(name, text)], cx),
            Editing::Subset(id) => self.rename_subset(&id, text, cx),
            Editing::Export(figure) => self.read_export(figure, &text),
            Editing::Option(o) => {
                if let Some(value) = o.read(&text) {
                    self.tune(&o, value, cx);
                }
            }
        }
        cx.notify();
    }

    // -- what is changed of the plot -------------------------------------------------

    /// What was changed of the plot shown, or of the chosen plot of the grid.
    fn changes(&self, of_panel: bool) -> Option<&Map<String, Value>> {
        match self.chosen_panel().filter(|_| of_panel) {
            Some(i) => Some(&self.grid[i].tune),
            None => self.tunes.get(&self.view),
        }
    }

    /// What an option of the plot shown is set to.
    fn tuned<'a>(&'a self, o: &'a Opt) -> &'a Value {
        self.changes(o.of_panel)
            .and_then(|t| t.get(&o.key))
            .unwrap_or(&o.default)
    }

    fn tune(&mut self, o: &Opt, value: Value, cx: &mut Context<Self>) {
        let tune = match self.chosen_panel().filter(|_| o.of_panel) {
            Some(i) => &mut self.grid[i].tune,
            None => self.tunes.entry(self.view).or_default(),
        };
        // Only what is not as usual is kept, so there is something to tell them by.
        if value == o.default {
            tune.remove(&o.key);
        } else {
            tune.insert(o.key.clone(), value);
        }
        self.tunes.retain(|_, tune| !tune.is_empty());
        cx.notify();
    }

    /// An option of the plot shown, if it has it.
    fn option(&self, key: &str) -> Option<&Opt> {
        let (_, sections) = self.options.as_ref().filter(|(v, _)| *v == self.view)?;
        let mut all = sections.iter().flat_map(|s| &s.options);
        all.find(|o| o.key == key)
    }

    /// The angles a map is seen from, if it is in 3D.
    fn seen_from(&self) -> Option<(f64, f64)> {
        let angle = |key| self.tuned(self.option(key)?).as_f64();
        Some((angle("turn")?, angle("tilt")?))
    }

    /// Turns a map in 3D by as far as it was dragged: half a degree for each point.
    fn turn_map(&mut self, from: (f64, f64), by: Point<Pixels>, cx: &mut Context<Self>) {
        let far = |v: Pixels| f64::from(f32::from(v)) * 0.5;
        let turn = (from.0 - far(by.x) + 180.).rem_euclid(360.) - 180.;
        let tilt = (from.1 + far(by.y)).clamp(-90., 90.);
        self.hover = None;
        for (key, angle) in [("turn", turn), ("tilt", tilt)] {
            if let Some(o) = self.option(key).cloned() {
                self.tune(&o, json!(angle.round()), cx);
            }
        }
    }

    fn untune(&mut self, cx: &mut Context<Self>) {
        self.editing = None;
        self.open = None;
        match self.chosen_panel() {
            Some(i) => self.grid[i].tune.clear(),
            None => {
                self.tunes.remove(&self.view);
            }
        }
        cx.notify();
    }

    // -- the plot --------------------------------------------------------------------

    fn look(&self, cx: &App) -> Look {
        self.look_at(self.view, cx)
    }

    /// The plot as the engine is asked for it.
    fn spec(&self, width: f32, height: f32, scale: f32, cx: &App) -> Value {
        let look = self.look(cx);
        let mut spec = look.spec(width as u32, height as u32, scale, &self.hidden);
        if self.view == View::Grid {
            spec["panels"] = json!(self.grid_specs(cx));
        }
        spec
    }

    fn look_at(&self, view: View, cx: &App) -> Look {
        let settings = cx.global::<Settings>();
        let (groups, numbers) = view.colors(self.by_kind());
        // One that was taken out of a grid keeps the colours it has there.
        let own = self.colored_alone().filter(|_| view == self.view);
        let own = own.map(|i| &self.grid[i]);
        let own_palette = own.and_then(|l| l.own_palette.clone());
        let own_ramp = own.and_then(|l| l.own_ramp.clone());
        let palette = own_palette.as_ref().unwrap_or(&settings.palette);
        let ramp = own_ramp.as_ref().unwrap_or(&settings.ramp);
        Look {
            view,
            embedding: self.embedding.clone(),
            by: self.by.clone(),
            group: self.grouping.clone(),
            genes: self.genes.clone(),
            chosen: self.chosen.clone(),
            against: self.against.clone(),
            labels: settings.labels,
            arrows: settings.arrows,
            palette: groups.then(|| palette.clone()),
            ramp: numbers.then(|| ramp.clone()),
            own_palette,
            own_ramp,
            test: Some(settings.test.clone()),
            lit: self.lit.clone(),
            cutoffs: (
                self.params.min_genes,
                self.params.max_genes,
                self.params.max_mito,
            ),
            dark: theme::draws_dark(),
            tune: self.tunes.get(&view).cloned().unwrap_or_default(),
        }
    }

    /// An empty tab has nothing to adjust, nor has a page of the analysis. While something runs, a
    /// page is only out of sight.
    fn has_sidebar(&self) -> bool {
        let page = self.reading.filter(|page| self.has_page(*page));
        let reading = self.analysing && page.is_some();
        theme::sidebar() && self.info.is_some() && !self.is_empty() && !reading
    }

    /// Whether the panel at the left is shown. Without data it always is, as it is where a file
    /// is opened.
    pub fn has_panel(&self) -> bool {
        theme::panel() || self.info.is_none()
    }

    /// How much of the window is left of the view: the panel and its line.
    fn aside(&self) -> f32 {
        if self.has_panel() {
            self.panel_width + 1.
        } else {
            0.
        }
    }

    /// The view, without the tabs over it and the panels at its sides.
    fn stage_size(&self, window: &Window) -> gpui::Size<Pixels> {
        let whole = window.viewport_size();
        let top = crate::ui::workspace::TOP;
        let list = if self.has_sidebar() { SIDEBAR } else { 0. };
        size(
            whole.width - px(self.aside() + list),
            whole.height - px(top),
        )
    }

    /// The room for the plot, from the stage's top left corner.
    fn room(&self, window: &Window) -> Bounds<Pixels> {
        let stage = self.stage_size(window);
        let below = px(BELOW).max(self.pills.get() + px(22.));
        Bounds::new(
            point(px(ASIDE), px(ABOVE)),
            size(
                (stage.width - px(2. * ASIDE)).max(px(160.)),
                (stage.height - px(ABOVE) - below).max(px(120.)),
            ),
        )
    }

    /// The size that was set for the plot shown: across, and down.
    fn own_size(&self) -> (Option<f32>, Option<f32>) {
        let tune = self.tunes.get(&self.view);
        let side = |key| tune.and_then(|t| t.get(key)?.as_f64()).map(|v| v as f32);
        (side("plot_width"), side("plot_height"))
    }

    /// The size to draw the plot at: what was set, or else all the room there is.
    fn asked_size(&self, window: &Window) -> gpui::Size<f32> {
        let room = self.room(window).size;
        let room = self.shaped(size(room.width.into(), room.height.into()));
        let (width, height) = self.own_size();
        size(
            width.unwrap_or(room.width.round()),
            height.unwrap_or(room.height.round()),
        )
    }

    /// The size the plot shown is drawn at. One plot whose panels keep their shape is made
    /// smaller by the engine, which knows what is around them.
    fn drawn_size(&self, window: &Window) -> gpui::Size<f32> {
        match &self.picture {
            Some(p) if self.keeps_shape() && !self.has_several() => size(p.width, p.height),
            _ => self.asked_size(window),
        }
    }

    /// Where the plot goes: as large as fits the room, magnified and moved. One that was
    /// given a size is not made larger than that.
    fn place(&self, window: &Window) -> Bounds<Pixels> {
        let room = self.room(window);
        let Some(picture) = &self.picture else {
            return room;
        };
        let fit = (f32::from(room.size.width) / picture.width)
            .min(f32::from(room.size.height) / picture.height);
        // A grid is laid out in more than it is shown at, so its own size is not the measure.
        let fit = match self.own_size() {
            (Some(width), _) => fit.min(width / picture.width),
            (_, Some(height)) => fit.min(height / picture.height),
            _ => fit,
        };
        let size = size(
            px(picture.width * fit * self.zoom),
            px(picture.height * fit * self.zoom),
        );
        Bounds::centered_at(room.center() + self.pan, size)
    }

    /// Asks for the plot as it should be now, unless it is there or one is under way.
    /// Called for every frame, so whatever changed while one was being drawn is in the
    /// next.
    fn keep_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.note_page();
        if self.painted_in != self.palette_shown(cx) {
            self.regroup(cx);
        }
        for image in self.stale.drain(..) {
            let _ = window.drop_image(image);
        }
        if self.info.is_none() || self.busy.is_some() || self.drawing.is_some() {
            return;
        }
        // The plot behind it would keep the cells that go waiting.
        if self.page() == Some(behind::Page::Cells) {
            return self.keep_choosing(cx);
        }
        if self.page() == Some(behind::Page::Clusters) {
            return self.keep_clustering(cx);
        }
        if self.page() == Some(behind::Page::Methods) {
            return self.keep_writing(cx);
        }
        if self.page() == Some(behind::Page::Compare) {
            return self.keep_comparing(cx);
        }
        if !self.can_show(self.view) {
            return;
        }
        let gpui::Size { width, height } = self.asked_size(window);
        let scale = (window.scale_factor() * sharpness(self.zoom)).min(LARGEST / width.max(height));
        let mut spec = self.spec(width, height, (scale * 100.).round() / 100., cx);
        // The map leaves room for the legends of its other pages, and so stays in place.
        if self.view == View::Embedding && self.pages.len() > 1 {
            spec["beside"] = json!(self.pages);
        }
        let key = format!("{}{spec}", self.revision);
        if self.picture.as_ref().is_some_and(|p| p.key == key) {
            if !self.ranked {
                self.set.update(cx, |set, cx| set.rank_genes(cx));
            }
            return self.look_closer(spec, window, cx);
        }
        if self.refused.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let data = self.data;
        let view = self.view;
        let drawn = drawn_key(view, self.embedding.as_deref());
        let dark = theme::draws_dark();
        let (_, mut answers) = engine::shared().ask(data, "plot", json!({ "spec": spec }));
        self.drawing = Some(cx.spawn(async move |this, cx| {
            let result = loop {
                match answers.next().await {
                    Some(Answer::Progress { .. }) => {}
                    Some(Answer::Done(mut value)) if value["refused"].is_string() => {
                        let why = value["refused"].as_str().unwrap_or_default().to_string();
                        let options = serde_json::from_value(value["options"].take());
                        let _ = this.update(cx, |this, _| {
                            // What it compares may be the reason, and can be changed.
                            if this.data == data {
                                this.options = options.ok().map(|o| (view, Arc::new(o)));
                            }
                        });
                        break Err((why, false));
                    }
                    Some(Answer::Done(value)) => {
                        // Unpacking a large picture takes longer than a frame.
                        break cx
                            .background_executor()
                            .spawn(async move { unpack(value) })
                            .await
                            .map_err(|e| (e.to_string(), false));
                    }
                    Some(Answer::Failed { error, gone, .. }) => break Err((error, gone)),
                    None => return,
                }
            };
            let _ = this.update(cx, |this, cx| {
                if this.data != data {
                    return;
                }
                this.drawing = None;
                match result {
                    Ok(new) => {
                        this.options = Some((view, Arc::new(new.options)));
                        this.panel_options = Arc::new(new.panels);
                        this.drop_picture();
                        this.refused = None;
                        if view != View::Grid {
                            this.set.update(cx, |set, cx| set.drew(drawn, cx));
                        }
                        this.picture = Some(Picture {
                            key,
                            dark,
                            ..new.picture
                        });
                    }
                    Err((_, true)) => this.set.update(cx, |set, cx| set.lost(cx)),
                    Err((error, _)) => {
                        this.drop_picture();
                        this.refused = Some((key, error.into()));
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Whether what is shown needs no new plot for the colours to come, or has it.
    pub fn is_ready_to_turn(&self) -> bool {
        let shows_plot = self.page().is_none() && self.busy.is_none() && self.can_show(self.view);
        let picture = self.picture.as_ref().filter(|_| shows_plot);
        picture.is_none_or(|p| p.dark == theme::draws_dark())
    }

    fn drop_picture(&mut self) {
        if let Some(old) = self.picture.take() {
            self.stale.push(old.image);
        }
        self.drop_detail();
        self.hover = None;
    }

    pub fn reset_zoom(&mut self) {
        self.zoom = 1.;
        self.pan = Point::default();
        self.hover = None;
    }

    pub fn magnify(&mut self, by: f32, cx: &mut Context<Self>) {
        let middle = self.painted.get().center() - self.pan;
        self.zoom_about(by, middle, cx);
    }

    /// Magnifies, keeping what is under a place of the window where it is.
    fn zoom_about(&mut self, by: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let old = self.zoom;
        self.zoom = (old * by).clamp(FARTHEST, CLOSEST);
        let by = self.zoom / old;
        let from = at - self.painted.get().center();
        self.pan = point(
            self.pan.x + from.x * (1. - by),
            self.pan.y + from.y * (1. - by),
        );
        self.hold();
        self.hover = None;
        cx.notify();
    }

    /// Keeps the plot from being moved out of sight.
    fn hold(&mut self) {
        let shown = self.painted.get().size;
        let far = |side: Pixels| side * 0.5;
        let limit = |v: Pixels, most: Pixels| v.max(-most).min(most);
        self.pan = if self.zoom <= 1.001 {
            Point::default()
        } else {
            point(
                limit(self.pan.x, far(shown.width)),
                limit(self.pan.y, far(shown.height)),
            )
        };
    }

    fn tip_at(&self, at: Point<Pixels>) -> Option<Tip> {
        let picture = self.picture.as_ref().filter(|_| !self.is_empty())?;
        let shown = self.painted.get();
        if !shown.contains(&at) {
            return None;
        }
        let scale = f32::from(shown.size.width) / picture.width;
        let there = at - shown.origin;
        picture
            .tips
            .at(f32::from(there.x) / scale, f32::from(there.y) / scale)
    }

    fn on_scroll(&mut self, e: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.picture.is_none() || self.busy.is_some() {
            return;
        }
        let lines = f32::from(e.delta.pixel_delta(px(20.)).y) / 20.;
        self.zoom_about((lines * 0.08).clamp(-0.5, 0.5).exp(), e.position, cx);
    }

    fn on_stage_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.listing = false;
        self.finish_editing(cx);
        window.focus(&self.focus);
        if self.can_pick() && (self.picking || e.modifiers.shift) {
            self.start_loop(e.position);
        } else if e.click_count >= 2 {
            self.reset_zoom();
            if let Some(tune) = self.tunes.get_mut(&self.view) {
                tune.retain(|key, _| key != "turn" && key != "tilt");
            }
        } else {
            self.drag = Some(Drag {
                from: e.position,
                pan: self.pan,
                turned: self.seen_from(),
                moved: false,
            });
        }
        cx.notify();
    }

    fn on_mouse_move(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.resizing {
            theme::set_side_width(f32::from(e.position.x));
            // Not wider than is seen, or it would jump once the window is larger.
            theme::set_side_width(side_width(window));
            return cx.notify();
        }
        if self.sizing.is_some() {
            let (room, asked, shown) = (
                self.room(window).size,
                self.drawn_size(window),
                self.painted.get(),
            );
            // It stays in the middle, so both of its sides move.
            let scale = f32::from(shown.size.width) / asked.width;
            let side = |half: Pixels, room: Pixels, least: f32| {
                let most = f32::from(room) / scale;
                (2. * f32::from(half) / scale).min(most).max(least).round()
            };
            let to = e.position - shown.center();
            self.sizing = Some(size(
                side(to.x, room.width, 160.),
                side(to.y, room.height, 120.),
            ));
            return cx.notify();
        }
        if self.drag_cutoff(e.position, cx) || self.draw_loop(e.position, cx) {
            return;
        }
        if let Some(drag) = &mut self.drag {
            let by = e.position - drag.from;
            drag.moved |= f32::from(by.x).abs() + f32::from(by.y).abs() > 4.;
            let turned = drag.turned;
            if let Some(from) = turned.filter(|_| drag.moved) {
                self.turn_map(from, by, cx);
            } else if drag.moved {
                self.pan = drag.pan + by;
                self.hover = None;
                self.hold();
                cx.notify();
            }
        }
    }

    fn on_stage_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.drag.as_ref().is_some_and(|d| d.moved)
            || self.resizing
            || self.sizing.is_some()
            || self.around.is_some()
            || self.busy.is_some()
        {
            return;
        }
        let hover = self.tip_at(e.position).map(|tip| (tip, e.position));
        if hover.is_some() || self.hover.is_some() {
            self.hover = hover;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.sizing.take() {
            if to != self.drawn_size(window) {
                let tune = self.tunes.entry(self.view).or_default();
                tune.insert("plot_width".into(), json!(to.width as i64));
                tune.insert("plot_height".into(), json!(to.height as i64));
            }
            cx.notify();
        }
        if std::mem::take(&mut self.resizing) {
            settings::change(cx, |_| {});
            cx.notify();
        }
        if self.drop_cutoff(e.position, cx) || self.close_loop(cx) {
            return;
        }
        let Some(drag) = self.drag.take() else { return };
        // A press on a plot of a grid selects it first, and one beside them all the whole grid.
        if !drag.moved && self.has_several() {
            let at = self.panel_at(e.position);
            if at != self.chosen_panel() {
                self.panel = at;
                return cx.notify();
            }
        }
        // A press on a mark that stands for a gene chooses the gene.
        if drag.moved || self.view == View::Embedding || self.view.takes_genes() {
            return;
        }
        let gene = self.tip_at(e.position).and_then(|tip| {
            let genes = &self.info.as_ref()?.genes;
            tip.lines
                .into_iter()
                .map(|(_, value)| value)
                .chain(tip.hidden)
                .find(|v| genes.contains(v))
        });
        if let Some(gene) = gene {
            self.choose_gene(&gene, cx);
        }
    }

    // -- saving ----------------------------------------------------------------------

    fn save_as(
        &mut self,
        ending: &'static str,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        self.open = None;
        let Some(info) = &self.info else { return };
        let subset = info
            .shown_subset()
            .map(|s| s.name.replace(['/', ':', '\\'], "-"));
        let folder = match self.origin.as_deref() {
            // What is kept by the app is tidied away, and what is saved is not to go with it.
            Some(origin)
                if !origin.starts_with("sample:")
                    && !Path::new(origin).starts_with(settings::home()) =>
            {
                Path::new(file_of(origin)).parent().map(Path::to_path_buf)
            }
            _ => dirs::document_dir(),
        }
        .or_else(dirs::home_dir)
        .unwrap_or_default();
        let title = subset.map_or(info.title.clone(), |s| format!("{}-{s}", info.title));
        let name = format!("{title}-{ending}");
        let mut chosen = cx.prompt_for_new_path(&folder, Some(&name));
        self.dialog = Some(cx.spawn(async move |this, cx| {
            while let Ok(Ok(Some(typed))) = chosen.await {
                let path = with_ending(&typed, ending);
                if path == typed || !path.exists() {
                    let _ = this.update(cx, |this, cx| then(this, path, cx));
                    return;
                }
                // The dialog asked about the name typed, not about the file that is there under
                // the whole name. Asked with that, it lets the user say whether to replace it.
                let folder = path.parent().unwrap_or(Path::new(""));
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                match cx.update(|cx| cx.prompt_for_new_path(folder, Some(&name))) {
                    Ok(again) => chosen = again,
                    Err(_) => return,
                }
            }
        }));
        cx.notify();
    }

    fn saved(&mut self, path: PathBuf, result: Result<Value, Failure>) {
        match result {
            Ok(_) => {
                self.error = None;
                self.saved = Some(path);
            }
            Err(f) if f.stopped => {}
            Err(f) => self.error = Some(f.error.into()),
        }
    }

    /// The plot as it is shown, on light paper unless its page is dark.
    fn plot_to(&self, path: &Path, cx: &App) -> Value {
        let (width, height) = self
            .picture
            .as_ref()
            .map_or((900., 640.), |p| (p.width, p.height));
        let mut spec = self.spec(width, height, 4., cx);
        spec["path"] = json!(path.to_string_lossy());
        spec
    }

    /// Says so where there is no plot, before a name is asked for one.
    fn nothing_to_save(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((_, why)) = &self.refused else {
            return false;
        };
        self.error = Some(why.clone());
        self.open = None;
        cx.notify();
        true
    }

    /// The analysis as `analysis.py` or as the notebook `analysis.ipynb`: the engine writes what the
    /// ending says.
    pub fn save_script(&mut self, name: &'static str, cx: &mut Context<Self>) {
        if self.nothing_to_save(cx) {
            return;
        }
        self.save_as(name, cx, |this, path, cx| {
            let with = json!({ "spec": this.plot_to(&path, cx), "path": path.to_string_lossy() });
            this.ask_soon("save_script", with, cx, |this, r, _| this.saved(path, r));
        });
    }

    fn save_comparison(&mut self, cx: &mut Context<Self>) {
        let spec = self.look(cx).spec(1, 1, 1., &[]);
        self.save_as("comparison.csv", cx, move |this, path, cx| {
            let with = json!({ "spec": spec, "path": path.to_string_lossy() });
            this.ask_soon("save_comparison", with, cx, |this, r, _| {
                this.saved(path, r)
            });
        });
    }

    pub fn can_save_markers(&self) -> bool {
        self.can_show(View::Markers) && self.busy.is_none()
    }

    pub fn save_markers(&mut self, cx: &mut Context<Self>) {
        let Some(column) = self.grouping.clone() else {
            return;
        };
        self.save_as("markers.csv", cx, move |this, path, cx| {
            let test = &cx.global::<Settings>().test;
            let with = json!({ "column": column, "path": path.to_string_lossy(), "test": test });
            this.ask_soon("save_markers", with, cx, |this, r, _| this.saved(path, r));
        });
    }

    pub fn save_data(&mut self, ending: &'static str, cx: &mut Context<Self>) {
        self.save_as(ending, cx, |this, path, cx| {
            let to = path.clone();
            let then = Self::then(cx, move |this, _| this.saved(path, Ok(Value::Null)));
            this.set.update(cx, |set, cx| set.save(&to, cx, then));
        });
    }
}

/// `CELLVIEW_SHOW=save` opens that menu by itself, `hover` reads out a cell and
/// `find:cd3` searches for that, `genes` opens the search, `zoom:8` magnifies
/// and `panel:1` chooses a plot of the grid: for photographing what a pointer brings up.
/// Not in a release.
#[cfg(debug_assertions)]
impl Viewer {
    pub fn show_off(&mut self, what: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.open = match what.as_str() {
                    "open" => Some(Dropdown::Open),
                    "save" => Some(Dropdown::Save),
                    "by" => Some(Dropdown::By),
                    "palette" => Some(Dropdown::Palette),
                    "against" => Some(Dropdown::Against),
                    "add" => Some(Dropdown::AddPlot),
                    "grid" => Some(Dropdown::Layout),
                    "empty" => {
                        this.clear(cx);
                        None
                    }
                    "pick" => {
                        this.pick_some(cx);
                        None
                    }
                    "layout" => {
                        this.start_layout(cx);
                        None
                    }
                    "cells" | "clusters" | "questions" | "methods" | "compare" | "code"
                    | "notebook" | "plan" | "data" => {
                        this.reading = behind::Page::from_key(&what);
                        None
                    }
                    "adjust" => {
                        theme::set_sidebar(true);
                        None
                    }
                    _ => None,
                };
                if what == "clusters" {
                    this.open_step(Some(Part::Clustering));
                    this.find_again(cx);
                }
                if what == "cells" {
                    this.open_step(Some(Part::Filtering));
                    // With some to be left out.
                    this.use_suggested(cx);
                }
                if what == "doublets" {
                    if this.params.doublets.is_none() {
                        this.turn(Knob::Doublets, true, cx);
                    }
                    this.parts = HashSet::from([Part::Doublets]);
                    this.open = Some(Dropdown::DoubletBatch);
                }
                if what == "batch" {
                    this.parts = HashSet::from([Part::Components]);
                    this.open = Some(Dropdown::Batch);
                }
                if what == "flavor" {
                    this.parts = HashSet::from([Part::Features]);
                    this.open = Some(Dropdown::Flavor);
                }
                if what == "test" {
                    this.find_markers(cx);
                    this.parts = HashSet::from([Part::Groups]);
                    this.open = Some(Dropdown::Test);
                }
                if let Some(tissue) = what.strip_prefix("types:") {
                    this.suggest_types(tissue.into(), false, cx);
                }
                if what == "scores" {
                    this.parts = HashSet::from([Part::Scores]);
                }
                if what == "plot" {
                    this.open_plot_menu(this.painted.get().center(), cx);
                }
                if what == "export" {
                    this.export(window, cx);
                }
                if what == "active" {
                    this.parts = HashSet::from([Part::Active]);
                    this.find_active(false, cx);
                }
                if what == "trajectory" {
                    this.parts = HashSet::from([Part::Trajectory]);
                    let made = this.info.as_ref().and_then(|i| i.trajectory.as_ref());
                    if let Some(column) = made.map(|t| t.column.clone()) {
                        this.show_column(column, cx);
                    }
                }
                if what == "split" {
                    this.parts = HashSet::from([Part::Groups]);
                    this.splitting.open = true;
                }
                if let Some(folder) = what.strip_prefix("combine:") {
                    let start = folder.ends_with('!');
                    let folder = folder.trim_end_matches('!');
                    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
                    let mut paths: Vec<_> = files.map(|f| f.path()).collect();
                    paths.sort();
                    this.combine_files(paths, window, cx);
                    if start {
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_secs(4)).await;
                            let _ = this.update(cx, |this, cx| this.combine_now(cx));
                        })
                        .detach();
                    }
                }
                if let Some(words) = what.strip_prefix("cellxgene:") {
                    let start = words.ends_with('!');
                    this.search_public(window, cx);
                    this.type_public(words.trim_end_matches('!'), cx);
                    if start {
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_secs(4)).await;
                            let _ = this.update(cx, |this, cx| this.get_public(cx));
                        })
                        .detach();
                    }
                }
                if what == "subset" {
                    this.start_subset(px(400.), window, cx);
                }
                if what == "subsets" {
                    this.open = Some(Dropdown::Subsets);
                }
                if what == "tissues" {
                    this.open = Some(Dropdown::Tissue);
                }
                if what == "full" {
                    window.toggle_fullscreen();
                }
                if what == "run" {
                    this.analyse(cx);
                }
                if what == "hover" {
                    let at = this.some_mark();
                    this.hover = at.and_then(|at| Some((this.tip_at(at)?, at)));
                    this.find_markers(cx);
                    this.parts.insert(Part::Columns);
                }
                if let Some(times) = what.strip_prefix("zoom:") {
                    this.magnify(times.parse().unwrap_or(1.), cx);
                }
                if what == "genes" {
                    this.focus_input(window, cx);
                }
                if let Some(i) = what.strip_prefix("panel:") {
                    this.panel = i.parse().ok();
                }
                if let Some(shelf) = what.strip_prefix("adjust:").and_then(Shelf::from_name) {
                    theme::set_sidebar(true);
                    this.shelf = shelf;
                }
                if let Some(text) = what.strip_prefix("adding") {
                    this.start_adding(window, cx);
                    // With a ! after it, the first found is chosen.
                    let (text, choose) = (text.trim_start_matches(':'), text.ends_with('!'));
                    this.type_addition(text.trim_end_matches('!').into(), cx);
                    if choose {
                        cx.spawn_in(window, async move |this, cx| {
                            cx.background_executor().timer(Duration::from_secs(2)).await;
                            let _ = this
                                .update_in(cx, |this, window, cx| this.submit_addition(window, cx));
                        })
                        .detach();
                    }
                }
                if let Some(text) = what.strip_prefix("find:") {
                    this.focus_input(window, cx);
                    this.input
                        .update(cx, |i, cx| i.set_text(text.to_string(), cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A place of the window with a mark under it.
    pub fn some_mark(&self) -> Option<Point<Pixels>> {
        let shown = self.painted.get();
        (0..400)
            .flat_map(|i| (0..400).map(move |j| (i, j)))
            .map(|(i, j)| {
                shown.origin
                    + point(
                        shown.size.width * (i as f32 / 400.),
                        shown.size.height * (j as f32 / 400.),
                    )
            })
            .find(|at| self.tip_at(*at).is_some())
    }
}

struct Unpacked {
    picture: Picture,
    options: Vec<Section>,
    panels: Vec<Vec<Section>>,
}

/// Turns the engine's answer into something to paint.
fn unpack(mut value: Value) -> anyhow::Result<Unpacked> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(value["png"].as_str().unwrap_or_default())?;
    let mut image = image::load_from_memory(&bytes)?.into_rgba8();
    let (width, height) = (
        value["width"].as_f64().unwrap_or(1.) as f32,
        value["height"].as_f64().unwrap_or(1.) as f32,
    );
    let scale = image.width() as f32 / width;
    let tips = Tips::read(value["tooltips"].take(), |x, y| {
        let pixel = image.get_pixel_checked((x * scale) as u32, (y * scale) as u32)?;
        let [red, green, blue, there] = pixel.0;
        (there > 0).then(|| u32::from_be_bytes([0, red, green, blue]))
    });
    // gpui paints blue first.
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let image = RenderImage::new(smallvec::smallvec![image::Frame::new(image)]);
    let mut panels: Vec<Vec<Section>> =
        serde_json::from_value::<Option<_>>(value["panels"].take())?.unwrap_or_default();
    for o in panels.iter_mut().flatten().flat_map(|s| &mut s.options) {
        o.of_panel = true;
    }
    Ok(Unpacked {
        picture: Picture {
            image: Arc::new(image),
            width,
            height,
            tips,
            cells: serde_json::from_value::<Option<_>>(value["cells"].take())?.unwrap_or_default(),
            blanks: serde_json::from_value::<Option<_>>(value["blanks"].take())?
                .unwrap_or_default(),
            dark: false,
            squeezed: value["squeezed"].as_bool(),
            about: value["about"].as_str().map(String::from),
            hiding: serde_json::from_value::<Option<_>>(value["hiding"].take())?
                .unwrap_or_default(),
            key: String::new(),
        },
        options: serde_json::from_value(value["options"].take())?,
        panels,
    })
}

/// The parts of a menu that have anything, with a line between them.
fn divided(parts: Vec<Vec<gpui::AnyElement>>) -> Vec<gpui::AnyElement> {
    let mut lines: Vec<gpui::AnyElement> = Vec::new();
    for part in parts.into_iter().filter(|p| !p.is_empty()) {
        if !lines.is_empty() {
            lines.push(divide().into_any_element());
        }
        lines.extend(part);
    }
    lines
}

/// Whether text is a path to a file, rather than a gene: no gene has a slash and an
/// existing file at the end of it.
fn looks_like_path(text: &str) -> bool {
    let text = text.trim();
    (text.contains('/') || text.contains('\\') || text.starts_with('~')) && expand(text).exists()
}

fn expand(text: &str) -> PathBuf {
    match text.strip_prefix('~') {
        Some(rest) => dirs::home_dir()
            .unwrap_or_default()
            .join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(text),
    }
}

impl Focusable for Viewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// ---------------------------------------------------------------------------
// The bar along the top
// ---------------------------------------------------------------------------

impl Viewer {
    fn toggle(&mut self, which: Dropdown, cx: &mut Context<Self>) {
        let here = self.open == Some(which) || self.shut.take() == Some(which);
        self.open = (!here).then_some(which);
        cx.notify();
    }

    fn closing(&self, d: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        d.on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.shut = this.open.take();
            cx.notify();
        }))
    }

    fn tab_with_menu(
        &self,
        which: Dropdown,
        id: &'static str,
        name: &'static str,
        says: &'static str,
        cx: &mut Context<Self>,
        card: impl FnOnce(&Self, &mut Context<Self>) -> gpui::Div,
    ) -> impl IntoElement {
        let open = self.open == Some(which);
        let list = open.then(|| {
            let list = card(self, cx);
            self.closing(list, cx)
        });
        div()
            .relative()
            .flex_none()
            // A press on a menu is not one on the title bar, which would move the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                tab(id, name, open, says)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(which, cx))),
            )
            .children(list.map(|list| deferred(list).with_priority(2)))
    }

    /// The menus, which the window draws in its title bar.
    pub fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let info = self.info.clone();
        let idle = self.busy.is_none();
        div()
            .id("toolbar")
            .flex()
            .flex_none()
            .h_full()
            .items_center()
            // In line with the window's buttons on either side.
            .pt(px(4.))
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.shut = None))
            .child(self.tab_with_menu(
                Dropdown::Open,
                "open",
                "Open",
                "Open a file or a sample",
                cx,
                Self::open_menu,
            ))
            .when(info.is_some() && idle, |d| {
                d.child(self.tab_with_menu(
                    Dropdown::Save,
                    "save",
                    "Save",
                    "Save plots, data or code",
                    cx,
                    Self::save_menu,
                ))
            })
    }

    fn open_menu(&self, cx: &mut Context<Self>) -> gpui::Div {
        let recent = settings::recent();
        menu(260.)
            .child(
                item("open-file", "Open a file…", false)
                    .child(keys("⌘O"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.prompt_open(false, window, cx)),
                    ),
            )
            .when(cfg!(not(target_os = "macos")), |d| {
                d.child(
                    item("open-folder", "Open a folder (cpx, zarr, 10x)…", false).on_click(
                        cx.listener(|this, _, window, cx| this.prompt_open(true, window, cx)),
                    ),
                )
            })
            .child(
                item("combine-samples", "Combine samples…", false)
                    .on_click(cx.listener(|this, _, window, cx| this.prompt_combine(window, cx))),
            )
            .child(
                item("search-public", "Search CELLxGENE…", false)
                    .on_click(cx.listener(|this, _, window, cx| this.search_public(window, cx))),
            )
            .child(divide())
            .child(heading("SAMPLES"))
            .child(
                item("open-sample", "PBMC 3k", false)
                    .child(label("blood cells, raw counts"))
                    .on_click(cx.listener(|this, _, _, cx| this.reopen(SAMPLE, cx))),
            )
            .children(SAMPLES.iter().map(|sample| {
                item(sample.origin, sample.name, false)
                    .child(label(told(sample)))
                    .on_click(cx.listener(|this, _, _, cx| this.reopen(sample.origin, cx)))
            }))
            .when(!recent.is_empty(), |d| {
                d.child(divide()).child(heading("RECENT")).children(
                    recent.into_iter().enumerate().map(|(i, origin)| {
                        item(("recent", i), clip(&origin_name(&origin), 38), false)
                            .on_click(cx.listener(move |this, _, _, cx| this.reopen(&origin, cx)))
                    }),
                )
            })
    }

    /// Asks which plot to have in the place of the one shown.
    pub fn change_plot(&mut self, cx: &mut Context<Self>) {
        self.filling = None;
        self.open = Some(Dropdown::ChangePlot);
        cx.notify();
    }

    fn open_plot_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.picture.is_none() || self.is_empty() || self.busy.is_some() {
            return;
        }
        self.finish_editing(cx);
        self.hover = None;
        self.pressed_at = at;
        self.open = Some(Dropdown::Plot);
        cx.notify();
    }

    /// What can be done with the plot, over it where it was pressed.
    fn plot_menu(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut first = Vec::new();
        if !self.analysing {
            if self.view != View::Grid {
                first.push(
                    item("plot-change", "Change the plot…", false)
                        .on_click(cx.listener(|this, _, _, cx| this.change_plot(cx)))
                        .into_any_element(),
                );
            }
            if self.taken.is_none() {
                first.push(
                    item("plot-beside", "Add a plot beside it…", false)
                        .child(keys("⌘G"))
                        .on_click(cx.listener(|this, _, _, cx| this.add_a_plot(cx)))
                        .into_any_element(),
                );
            }
        }
        if self.layers_option().is_some() {
            first.push(
                item("plot-layer", "Add a layer, scale or theme…", false)
                    .child(keys("⌘L"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open = None;
                        this.start_adding(window, cx)
                    }))
                    .into_any_element(),
            );
        }
        let mut look = self.look_items(cx);
        if self.can_pick() {
            look.push(
                item("plot-pick", "Select cells by drawing", self.picking)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open = None;
                        this.picking = !this.picking;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let copy = item("plot-copy", "Copy", false)
            .child(keys("⇧⌘C"))
            .on_click(cx.listener(|this, _, _, cx| this.copy_plot(cx)));
        let export = item("plot-export", "Export…", false)
            .child(keys("⌘S"))
            .on_click(cx.listener(|this, _, window, cx| this.export(window, cx)));
        let parts = vec![
            first,
            look,
            self.reset_item(cx),
            vec![copy.into_any_element(), export.into_any_element()],
        ];
        menu(250.)
            .relative()
            .top_0()
            .left_0()
            .children(divided(parts))
    }

    fn reset_item(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        if (self.zoom - 1.).abs() <= 0.001 {
            return Vec::new();
        }
        vec![item("menu-reset", "Reset the view", false)
            .child(keys("⌘0"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.open = None;
                this.reset_zoom();
                cx.notify();
            }))
            .into_any_element()]
    }

    /// The switches of the plot, but for its colours.
    fn look_items(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let (labels, arrows) = {
            let s = cx.global::<Settings>();
            (self.has_names(cx), s.arrows)
        };
        let mut first = Vec::new();
        if self.names_cells() {
            first.push(
                item("menu-labels", "Group names on the cells", labels)
                    .on_click(cx.listener(|this, _, _, cx| this.turn_names(cx)))
                    .into_any_element(),
            );
        }
        if self.view.on_cells() {
            first.push(
                item("menu-arrows", "Arrow axes", arrows)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_settings(cx, |s| s.arrows = !arrows)
                    }))
                    .into_any_element(),
            );
        }
        if !theme::sidebar() {
            first.push(
                item("menu-adjust", "Adjust the plot…", false)
                    .child(keys("⇧⌘A"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open = None;
                        window.dispatch_action(Box::new(crate::ui::workspace::AdjustPlot), cx)
                    }))
                    .into_any_element(),
            );
        }
        first
    }

    /// Whether the names of the groups can be written on the cells. In a tissue a group has no one
    /// place for its name.
    fn names_cells(&self) -> bool {
        let in_tissue = self.embedding.as_deref().is_some_and(is_tissue);
        self.view == View::Embedding && !in_tissue && self.by_kind() == Some(Kind::Groups)
    }

    /// Whether they are. The panel can leave them out of this plot alone.
    fn has_names(&self, cx: &App) -> bool {
        let tune = self.tunes.get(&self.view);
        cx.global::<Settings>().labels && tune.and_then(|t| t.get(NAMES)) != Some(&json!(false))
    }

    /// Writes them, also where the panel had left them out, or no longer does.
    fn turn_names(&mut self, cx: &mut Context<Self>) {
        let on = !self.has_names(cx);
        if let Some(tune) = self.tunes.get_mut(&self.view).filter(|_| on) {
            tune.remove(NAMES);
        }
        self.tunes.retain(|_, tune| !tune.is_empty());
        self.change_settings(cx, |s| s.labels = on);
    }

    /// The palettes the plot shown can be drawn in. The menu stays while they are tried.
    fn palette_items(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let Some(info) = &self.info else {
            return Vec::new();
        };
        let (groups, numbers) = self.colors();
        let (palette, ramp) = (self.colors_now(true, cx), self.colors_now(false, cx));
        let mut out = Vec::new();
        for (of_groups, list, now, title) in [
            (true, &info.palettes.groups, palette, "GROUPS"),
            (false, &info.palettes.numbers, ramp, "NUMBERS"),
        ] {
            if !(if of_groups { groups } else { numbers }) {
                continue;
            }
            if groups && numbers {
                out.push(heading(title).into_any_element());
            }
            let (now, alone) = now;
            if self.colored_alone().is_some() {
                let id = if of_groups {
                    "palette-as-all"
                } else {
                    "ramp-as-all"
                };
                out.push(
                    item(id, "As the other plots", !alone)
                        .flex_none()
                        .debug_selector(move || id.into())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose_colors(of_groups, None, cx)
                        }))
                        .into_any_element(),
                );
            }
            let mut family = "";
            for p in list {
                if p.family != family {
                    family = &p.family;
                    out.push(
                        div()
                            .px(px(8.))
                            .pt(px(6.))
                            .pb(px(2.))
                            .child(label(family.to_string()))
                            .into_any_element(),
                    );
                }
                let key = p.key.clone();
                let id = format!("{}-{key}", if of_groups { "palette" } else { "ramp" });
                out.push(
                    item(SharedString::from(id.clone()), p.name.clone(), now == key)
                        .flex_none()
                        .debug_selector(move || id)
                        .child(swatch(&p.colors))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose_colors(of_groups, Some(key.clone()), cx)
                        }))
                        .into_any_element(),
                );
            }
        }
        out
    }

    fn save_menu(&self, cx: &mut Context<Self>) -> gpui::Div {
        let log = self.can_show(View::Markers);
        menu(250.)
            .child(heading("PLOT"))
            .child(
                item("copy-plot", "Copy the plot", false)
                    .child(keys("⇧⌘C"))
                    .on_click(cx.listener(|this, _, _, cx| this.copy_plot(cx))),
            )
            .child(
                item("save-plot", "Export the plot…", false)
                    .child(keys("⌘S"))
                    .on_click(cx.listener(|this, _, window, cx| this.export(window, cx))),
            )
            .child(divide())
            .child(heading("DATA"))
            .child(
                item("save-h5ad", "AnnData (h5ad)…", false)
                    .on_click(cx.listener(|this, _, _, cx| this.save_data("cellview.h5ad", cx))),
            )
            .child(
                item("save-cpx", "Cytoplex (cpx)…", false)
                    .on_click(cx.listener(|this, _, _, cx| this.save_data("cellview.cpx", cx))),
            )
            .when(log, |d| {
                d.child(
                    item("save-markers", "Marker genes (CSV)…", false)
                        .on_click(cx.listener(|this, _, _, cx| this.save_markers(cx))),
                )
            })
            .when(
                matches!(self.view, View::Volcano | View::Conditions) && self.picture.is_some(),
                |d| {
                    d.child(
                        item("save-comparison", "This comparison (CSV)…", false)
                            .on_click(cx.listener(|this, _, _, cx| this.save_comparison(cx))),
                    )
                },
            )
            .child(divide())
            .child(heading("CODE"))
            .child(
                item("save-script", "Python script…", false)
                    .on_click(cx.listener(|this, _, _, cx| this.save_script("analysis.py", cx))),
            )
            .child(
                item("save-notebook", "Jupyter notebook…", false)
                    .on_click(cx.listener(|this, _, _, cx| this.save_script("analysis.ipynb", cx))),
            )
    }
}

// ---------------------------------------------------------------------------
// The panel
// ---------------------------------------------------------------------------

impl Viewer {
    /// What is open, beside the logo. How many groups there are changes with the clusters, and
    /// is said where they are.
    fn summary(&self, info: &Info, cx: &mut Context<Self>) -> impl IntoElement {
        let source = if self.origin.as_deref().map(file_of) == Some(SAMPLE) {
            "PBMC 3k, from 10x Genomics".to_string()
        } else if let Some(sample) = self.origin.as_deref().and_then(dataset::sample) {
            sample.source.to_string()
        } else if let Some(source) = &info.source {
            source.clone()
        } else {
            let home = dirs::home_dir().unwrap_or_default();
            match Path::new(&info.path).strip_prefix(&home) {
                Ok(rest) => format!("~/{}", rest.display()),
                Err(_) => info.path.clone(),
            }
        };
        let kind = match info.layer_kind.as_str() {
            "counts" => "raw counts",
            "log" => "log-normalised values",
            "normalized" => "normalised values",
            _ => "values of an unknown kind",
        };
        // Each says while the pointer is on it how many there were.
        let within = info.subset.as_ref().map_or("file", |_| "subset");
        let count = |id: &'static str, now: usize, read: usize| {
            let out = match read.saturating_sub(now) {
                0 => "None filtered out".to_string(),
                out => format!("{} filtered out", thousands(out)),
            };
            div()
                .id(id)
                .debug_selector(move || id.into())
                .hover(|s| s.text_color(theme::ink()))
                .tooltip(named_tip(
                    format!("{} {id} in the {within}", thousands(read)),
                    out,
                ))
                .child(match info.subset {
                    Some(_) if id == "cells" => {
                        format!(
                            "{} of {} {id}",
                            thousands(now),
                            thousands(info.cells_in_file)
                        )
                    }
                    _ => format!("{} {id}", thousands(now)),
                })
        };
        div()
            .debug_selector(|| "summary".into())
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id("source")
                    // gpui ends a long name with dots only where it is told the width: that of
                    // the panel without its edges and the logo.
                    .w(px(self.panel_width - 82.))
                    .truncate()
                    .text_size(px(14.))
                    .line_height(px(18.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::ink())
                    .tooltip(named_tip(
                        source,
                        format!("{}, plotted as {kind}", info.format.to_uppercase()),
                    ))
                    .child(info.title.clone()),
            )
            .children(self.side_line(info, cx))
            .children(self.subset_line(info, cx))
            .child(
                div()
                    .flex()
                    .gap(px(5.))
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .text_color(theme::muted())
                    .child(count("cells", info.cells, info.cells_read))
                    .child("·")
                    .child(count("genes", info.genes.len(), info.genes_read)),
            )
    }

    /// The logo, with the name of the app until there is a file to name.
    fn masthead(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mark = |side: f32| {
            gpui::img(self.mark[usize::from(theme::dark())].clone())
                .size(px(side))
                .flex_none()
        };
        let line = div().flex().items_center().px(px(20.));
        if let Some(info) = self.info.as_ref().or(self.turning.as_ref()) {
            let line = line.gap(px(10.)).child(mark(32.));
            return line.child(self.summary(info, cx));
        }
        line.gap(px(7.)).child(mark(26.)).child(
            div()
                .font_family(theme::ROUNDED)
                .font_weight(gpui::FontWeight::BOLD)
                .text_size(px(20.))
                .line_height(px(26.))
                .whitespace_nowrap()
                .text_color(theme::ink())
                .child("cellview"),
        )
    }

    /// Where the path of a file is typed, while none is open.
    fn path_field(&self, focused: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.input.read(cx).text().trim().is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(20.))
            .child(
                div()
                    .id("path-field")
                    .debug_selector(|| "path-field".into())
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(40.))
                    .pl(px(12.))
                    .pr(px(7.))
                    .rounded(px(9.))
                    .bg(if focused {
                        theme::surface()
                    } else {
                        theme::sunken()
                    })
                    .border_1()
                    .border_color(if focused {
                        theme::border_focus()
                    } else {
                        theme::border()
                    })
                    .text_size(px(12.5))
                    .text_color(theme::text())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(!empty, |d| d.font_family(theme::MONO))
                            .child(self.input.clone()),
                    )
                    .child(
                        div()
                            .id("run")
                            .debug_selector(|| "run".into())
                            .flex_none()
                            .h(px(26.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .rounded(px(6.))
                            .text_size(px(11.))
                            .when(!empty, |d| {
                                d.bg(theme::ink())
                                    .text_color(theme::on_ink())
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.86))
                            })
                            .when(empty, |d| {
                                d.border_1()
                                    .border_color(theme::border())
                                    .text_color(theme::faint())
                            })
                            .child("↵")
                            .tooltip(tip("Open this file"))
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(theme::faint())
                    .child("h5ad, 10x h5 or folder, zarr or cpx; or drop it here"),
            )
    }

    /// The place of a gene among the highly variable ones.
    fn variability(&self, gene: &str) -> Option<usize> {
        let info = self.info.as_ref()?;
        let ranked = info.genes.iter().take(info.variable);
        ranked.into_iter().position(|g| g == gene).map(|i| i + 1)
    }

    /// The search for genes and columns, over the window while it is open.
    fn search_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.input.read(cx).text().trim().to_string();
        let path = looks_like_path(&text);
        let hint = if path {
            "↵ to open it here"
        } else if text.is_empty() {
            "The genes that vary most among the cells · ↑↓ to choose · ↵ to show"
        } else {
            "↑↓ to choose · ↵ to show · esc to close"
        };
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        // Twelve at a time, with the one chosen always among them.
        let from = self.highlight.saturating_sub(11);
        for (i, hit) in self.hits.iter().enumerate().skip(from).take(12) {
            rows.push(
                div()
                    .id(("hit", i))
                    .debug_selector(move || format!("hit-{i}"))
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(i == self.highlight, |d| d.bg(theme::sunken()))
                    .hover(|s| s.bg(theme::sunken()))
                    .child(
                        div()
                            .font_family(theme::MONO)
                            .text_size(px(11.5))
                            .text_color(theme::ink())
                            .child(clip(hit.name(), 30)),
                    )
                    .child(label(match hit {
                        Hit::Gene(gene) => match self.variability(gene) {
                            Some(place) => format!("variable · {place}"),
                            None => "gene".into(),
                        },
                        Hit::Column(_) => "cells".into(),
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_hit(i, cx)))
                    .into_any_element(),
            );
        }
        let card = div()
            .debug_selector(|| "search".into())
            .w(px(420.))
            .p(px(6.))
            .rounded(px(11.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .flex()
            .flex_col()
            // The wheel over it is not for the plot behind.
            .occlude()
            .on_mouse_down(MouseButton::Left, swallow)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.listing = false;
                cx.notify();
            }))
            .child(
                div()
                    .px(px(10.))
                    .py(px(9.))
                    .text_size(px(14.))
                    .text_color(theme::text())
                    .child(self.input.clone()),
            )
            .child(divide())
            .when(!path, |d| d.children(rows))
            .when(!path && !text.is_empty() && self.hits.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .text_size(px(11.))
                        .text_color(theme::faint())
                        .child(format!("Nothing is called “{}”", clip(&text, 24))),
                )
            })
            .child(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .text_size(px(10.5))
                    .text_color(theme::faint())
                    .child(hint),
            );
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(card)
    }

    /// What went wrong or was saved, over the view while the panel that says so is away.
    fn told(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.has_panel() || self.error.is_none() && self.saved.is_none() {
            return None;
        }
        let close = div()
            .id("dismiss")
            .debug_selector(|| "dismiss".into())
            .px(px(3.))
            .text_size(px(11.))
            .text_color(theme::faint())
            .cursor_pointer()
            .hover(|s| s.text_color(theme::ink()))
            .tooltip(tip("Dismiss"))
            .on_click(cx.listener(|this, _, _, cx| {
                (this.error, this.saved) = (None, None);
                cx.notify();
            }))
            .child("×");
        let card = card()
            .absolute()
            .top(px(28.))
            .left(px(12.))
            .flex_row()
            .gap(px(8.))
            .occlude()
            .children(self.status(cx))
            .child(close);
        Some(card)
    }

    fn status(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let notes = self
            .info
            .as_ref()
            .filter(|i| self.has_panel() && !i.notes.is_empty())
            .map(|i| i.notes.join(" "));
        if self.error.is_none() && notes.is_none() && self.saved.is_none() {
            return None;
        }
        Some(
            div()
                .w(px(self.panel_width - 40.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .text_size(px(11.))
                .children(self.error.clone().map(|e| {
                    trouble(e)
                        .text_size(px(11.))
                        .debug_selector(|| "error".into())
                }))
                .children(self.saved.clone().map(|path| {
                    let name = origin_name(&path.to_string_lossy());
                    div()
                        .id("saved")
                        .debug_selector(|| "saved".into())
                        .text_color(theme::muted())
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme::ink()))
                        .child(format!("Saved {} · show it", clip(&name, 30)))
                        .tooltip(tip("Show in folder"))
                        .on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path)))
                }))
                .children(notes.map(|n| div().text_color(theme::muted()).child(n)))
                .into_any_element(),
        )
    }

    fn examples(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let recent = settings::recent();
        let row = |id: gpui::ElementId, name: String, note: String, says: &'static str| {
            div()
                .id(id)
                .flex()
                .items_baseline()
                .gap(px(8.))
                .cursor_pointer()
                .tooltip(tip(says))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme::text())
                        .hover(|s| s.text_color(theme::ink()))
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(theme::faint())
                        .child(note),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap(px(7.))
            .child(label(spaced("SAMPLES")))
            .child(
                row(
                    "sample".into(),
                    "PBMC 3k".into(),
                    "2,700 blood cells, raw counts".into(),
                    "Open the sample",
                )
                .debug_selector(|| "sample".into())
                .on_click(cx.listener(|this, _, _, cx| this.reopen(SAMPLE, cx))),
            )
            .children(SAMPLES.iter().map(|sample| {
                row(
                    sample.origin.into(),
                    sample.name.into(),
                    told(sample),
                    "Download and open",
                )
                .debug_selector(|| sample.origin.into())
                .on_click(cx.listener(|this, _, _, cx| this.reopen(sample.origin, cx)))
            }))
            .child(div().h(px(8.)))
            .child(label(spaced("PUBLIC DATA")))
            .child(
                row(
                    "public-data".into(),
                    "CELLxGENE…".into(),
                    "2,000 datasets and more".into(),
                    "Search public datasets",
                )
                .debug_selector(|| "public-data".into())
                .on_click(cx.listener(|this, _, window, cx| this.search_public(window, cx))),
            )
            .when(!recent.is_empty(), |d| {
                d.child(div().h(px(8.)))
                    .child(label(spaced("RECENT")))
                    .children(recent.into_iter().take(6).enumerate().map(|(i, origin)| {
                        row(
                            ("again", i).into(),
                            clip(&origin_name(&origin), 40),
                            String::new(),
                            "Open again",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.reopen(&origin, cx)))
                    }))
            })
            .into_any_element()
    }

    /// The parts of the panel for what is open.
    fn sections(&self, info: &Arc<Info>, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        if self.analysing {
            out.extend(self.steps(info, cx));
            out.push(div().h(px(12.)).into_any_element());
            out.extend(self.downstream(info, cx));
            return out;
        }
        if self.grouping.is_some() {
            out.push(self.group_part(info, cx));
        }
        out.push(self.gene_part(cx));
        out.push(self.score_part(info, cx));
        if !info.columns.is_empty() {
            out.push(self.column_part(info, cx));
        }
        out
    }

    fn fold(
        &self,
        part: Part,
        id: &'static str,
        name: &'static str,
        note: Option<String>,
        cx: &mut Context<Self>,
        body: impl FnOnce(&Self, &mut Context<Self>) -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let open = self.parts.contains(&part);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(9.))
                    .border_t_1()
                    .border_color(theme::border())
                    .cursor_pointer()
                    .text_color(theme::text())
                    .hover(|s| s.text_color(theme::ink()))
                    .child(div().flex_none().text_size(px(11.5)).child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_end()
                            .text_size(px(10.5))
                            .text_color(theme::muted())
                            .children(note),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(10.))
                            .flex()
                            .justify_center()
                            .text_size(px(13.))
                            .line_height(px(13.))
                            .text_color(theme::muted())
                            .child(if open { "−" } else { "+" }),
                    )
                    .tooltip(tip(if open { "Fold" } else { "Unfold" }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.parts.remove(&part) {
                            this.parts.insert(part);
                        }
                        cx.notify();
                    })),
            )
            .when(open, |d| d.child(div().pb(px(12.)).child(body(self, cx))))
            .into_any_element()
    }

    fn group_part(&self, info: &Arc<Info>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let column = self.grouping.clone().unwrap_or_default();
        let can_rank = self.can_show(View::Markers);
        let total = info.cells.max(1);
        self.fold(
            Part::Groups,
            "part-groups",
            "Groups",
            Some(clip(&column, 26)),
            cx,
            |this, cx| {
                let test = &cx.global::<Settings>().test;
                let markers = this
                    .markers
                    .as_ref()
                    .filter(|((c, t), _)| *c == column && t == test);
                let rows = this.groups.iter().enumerate().map(|(i, g)| {
                    let genes = markers
                        .and_then(|(_, sets)| sets.iter().find(|s| s.group == g.name))
                        .map(|s| s.genes.iter().take(4).cloned().collect::<Vec<_>>())
                        .unwrap_or_default();
                    this.group_row(i, g, genes, total, cx)
                });
                let mut rows: Vec<_> = rows.collect();
                let more = rows.len().saturating_sub(FEW);
                let all = this.parts.contains(&Part::AllGroups);
                if more > SPARE && !all {
                    rows.truncate(FEW);
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .when(can_rank, |d| {
                        d.child(div().pb(px(4.)).child(
                            setting_row(
                                "Marker test",
                                "test-name",
                                "Statistical test between groups",
                            )
                            .child(this.test_choices(cx)),
                        ))
                    })
                    .children(rows)
                    .when(more > SPARE, |d| {
                        let says = match all {
                            true => "Show fewer".to_string(),
                            false => format!("Show {more} more"),
                        };
                        d.child(
                            div()
                                .id("all-groups")
                                .debug_selector(|| "all-groups".into())
                                .py(px(3.))
                                .pl(px(16.))
                                .text_size(px(11.))
                                .text_color(theme::muted())
                                .cursor_pointer()
                                .hover(|s| s.text_color(theme::ink()))
                                .child(says)
                                .tooltip(tip(if all { "Largest groups only" } else { "All groups" }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if !this.parts.remove(&Part::AllGroups) {
                                        this.parts.insert(Part::AllGroups);
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(this.group_actions(can_rank && markers.is_none(), cx))
                    .when(can_rank && this.info.as_ref().is_some_and(|i| i.picked.as_ref() == Some(&column)), |d| {
                        d.child(
                            div()
                                .pt(px(6.))
                                .text_size(px(10.5))
                                .text_color(theme::muted())
                                .child("These groups were drawn on a map made from the same genes, so p-values between them look better than they are."),
                        )
                    })
                    .children(this.markers_error.clone().map(trouble))
                    .into_any_element()
            },
        )
    }

    /// What can be asked about the groups, under their list.
    fn group_actions(&self, unranked: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let small = |text: SharedString| {
            div()
                .text_size(px(10.5))
                .text_color(theme::muted())
                .child(text)
        };
        let row = || div().flex().flex_wrap().items_center().gap(px(6.));
        let subset = secondary(
            "subset",
            "Analyse subset…",
            "Run all steps on some groups only",
        )
        .on_click(cx.listener(|this, e: &gpui::ClickEvent, window, cx| {
            this.start_subset(e.position().y, window, cx)
        }));
        let mut asks = row().child(subset).children(self.split_buttons(cx));
        if unranked && self.finding {
            asks = asks.child(label("Comparing the groups…"));
        } else if unranked {
            asks = asks.child(
                secondary(
                    "find-markers",
                    "Find marker genes",
                    "Genes that set each group apart",
                )
                .on_click(cx.listener(|this, _, _, cx| this.find_markers(cx))),
            );
        }
        // Groups that were drawn are not of a type.
        let info = self.info.as_ref();
        let fixed = self
            .clusters()
            .is_none_or(|c| info.is_some_and(|i| i.picked.as_ref() == Some(&c)));
        let shown = self.groups.iter().any(|g| self.types_of(&g.name).is_some());
        let mut about = None;
        let tissues = info.map_or(&[][..], |i| &i.tissues);
        let of = |key: &String| tissues.iter().find(|t| t.key == *key);
        match &self.typing {
            _ if fixed => {}
            _ if info.is_some_and(|i| i.spots) => asks = asks.child(Self::no_types()),
            Typing::Working => asks = asks.child(label("Looking at the cells…")),
            Typing::Asking(key) => {
                let says = of(key).map_or(String::new(), |t| {
                    format!(
                        "For this tissue CellTypist has a model of {} types: {}. It is a \
                         download of {} MB. Your data stay on this computer.",
                        t.types, t.of, t.megabytes
                    )
                });
                let key = key.clone();
                about = Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(small(says.into()))
                        .child(
                            row()
                                .child(
                                    secondary(
                                        "get-model",
                                        "Download",
                                        "Download the cell type model",
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.suggest_types(key.clone(), true, cx)
                                        },
                                    )),
                                )
                                .child(
                                    secondary("no-model", "Not now", "Skip cell types").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.typing = Typing::No;
                                            cx.notify();
                                        }),
                                    ),
                                ),
                        ),
                )
            }
            Typing::Found(key, ..) if shown => {
                let tissue = of(key);
                asks = asks.child(self.tissue_choices(tissue.map(|t| &t.name), cx));
                let likely = self.likely_types().len();
                if likely > 0 {
                    asks = asks.child(
                        secondary(
                            "use-types",
                            format!("Use the {likely} over half"),
                            "Name groups by their main type",
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let likely = this.likely_types();
                            this.rename(&likely, cx)
                        })),
                    );
                }
                asks = asks.child(
                    secondary("hide-types", "Hide", "Hide the suggestions").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.typing = Typing::No;
                            cx.notify();
                        },
                    )),
                );
                about = tissue.map(|t| {
                    small(
                        format!(
                            "The share is how many cells of a group agree. CellTypist's model of {} \
                             knows {} types, and gives cells of another tissue one of them all the \
                             same. Press one to use it. Groups given one name become one.",
                            t.name.to_lowercase(), t.types
                        )
                        .into(),
                    )
                });
            }
            other => {
                asks = asks.child(self.tissue_choices(None, cx));
                if let Typing::Failed(why) = other {
                    about = Some(trouble(why.clone()));
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(6.))
            .child(asks)
            .children(self.split_settings(cx))
            .children(about)
    }

    /// In place of the tissues where the cells have no types.
    fn no_types() -> impl IntoElement {
        div()
            .id("no-types")
            .debug_selector(|| "no-types".into())
            .px(px(6.))
            .py(px(1.5))
            .rounded(px(4.))
            .text_size(px(10.5))
            .text_color(theme::muted())
            .bg(theme::sunken())
            .opacity(0.6)
            .child("Suggest cell types")
            .tooltip(tip(SPOTS))
    }

    /// The tissue the cells are from, which only the user knows.
    fn tissue_choices(&self, chosen: Option<&String>, cx: &mut Context<Self>) -> impl IntoElement {
        let tissues = self.info.as_ref().map_or(&[][..], |i| &i.tissues);
        let names: Vec<_> = tissues.iter().map(|t| t.name.clone()).collect();
        let now = names.iter().position(|n| Some(n) == chosen);
        let shown = chosen.map_or("Suggest cell types".into(), String::clone);
        self.small_menu(
            Dropdown::Tissue,
            "tissue",
            shown,
            names,
            now,
            cx,
            |this, i, cx| {
                let info = this.info.clone();
                if let Some(tissue) = info.as_ref().and_then(|known| known.tissues.get(i)) {
                    this.suggest_types(tissue.key.clone(), false, cx)
                }
            },
        )
    }

    fn group_row(
        &self,
        i: usize,
        g: &Group,
        genes: Vec<crate::data::Marker>,
        total: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let on_map = self.view == View::Embedding;
        let marked = match self.view {
            View::Volcano | View::Conditions => &self.chosen,
            View::Embedding => &self.lit,
            _ => &None,
        };
        let chosen = marked.as_ref() == Some(&g.name);
        let editing = match &self.editing {
            Some((Editing::Group(name), field, _)) if *name == g.name => Some(field.clone()),
            _ => None,
        };
        let (name, to_edit) = (g.name.clone(), g.name.clone());
        let share = 100. * g.cells as f64 / total as f64;
        // Beside the name goes what the cells look like, or else the best markers: as many as
        // there is room for, as the rest wrap out of sight.
        let beside = match self.types_of(&g.name) {
            _ if editing.is_some() => Vec::new(),
            Some(types) => vec![self.type_chip(i, g, types, cx)],
            None => genes
                .into_iter()
                .enumerate()
                .map(|(k, m)| {
                    let hint = format!(
                        "log FC {} · adj. p {}",
                        m.change.map_or("–".into(), |v| format!("{v:.2}")),
                        m.p.map_or("–".into(), |v| format!("{v:.1e}")),
                    );
                    let gene = m.gene.clone();
                    chip(
                        ("marker", i * 100 + k),
                        clip(&m.gene, 16),
                        self.by.as_ref() == Some(&m.gene),
                    )
                    .debug_selector(move || format!("marker-{i}-{k}"))
                    .tooltip(tip(hint))
                    .on_mouse_down(MouseButton::Left, swallow)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_gene(&gene, cx)))
                    .into_any_element()
                })
                .collect(),
        };
        div()
            .id(("group", i))
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(22.))
            .mx(px(-6.))
            .px(px(6.))
            .rounded(px(5.))
            .cursor_pointer()
            .when(chosen, |d| d.bg(theme::sunken()))
            .hover(|s| s.bg(theme::sunken()))
            .tooltip(tip(format!(
                "{share:.1}% of cells · double-click to rename"
            )))
            .child(div().flex_none().size(px(8.)).rounded_full().bg(g.hue()))
            .child(match editing {
                Some(field) => div()
                    .flex_1()
                    .min_w_0()
                    .px(px(4.))
                    .rounded(px(4.))
                    .bg(theme::surface())
                    .border_1()
                    .border_color(theme::border_focus())
                    .text_size(px(11.))
                    .on_mouse_down(MouseButton::Left, swallow)
                    .child(field)
                    .into_any_element(),
                None => div()
                    .debug_selector(move || format!("group-{i}"))
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(theme::text())
                    .child(clip(&g.name, 30))
                    .into_any_element(),
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .flex_1()
                    .min_w_0()
                    .h(px(18.))
                    .overflow_hidden()
                    .gap(px(4.))
                    .children(beside),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(theme::MONO)
                    .text_size(px(10.))
                    .text_color(theme::muted())
                    .child(thousands(g.cells)),
            )
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                if e.click_count() >= 2 {
                    this.lit = None;
                    return this.edit(Editing::Group(to_edit.clone()), window, cx);
                }
                this.compare(name.clone());
                // The cells in their groups again, after a gene.
                if on_map && this.by != this.grouping {
                    this.by = this.grouping.clone();
                } else if on_map {
                    this.lit = Some(name.clone()).filter(|n| this.lit.as_ref() != Some(n));
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The cell type a group looks like. One that is not of half its cells is in doubt.
    fn type_chip(
        &self,
        i: usize,
        g: &Group,
        types: &[(String, f32)],
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (label, share) = &types[0];
        let sure = *share > 0.5;
        let hint: Vec<_> = types
            .iter()
            .map(|(label, share)| format!("{label} {:.0}%", 100. * share))
            .collect();
        let called = [(g.name.clone(), label.clone())];
        div()
            .id(("type", i))
            .debug_selector(move || format!("type-{i}"))
            .flex()
            .gap(px(5.))
            .px(px(6.))
            .h(px(18.))
            .items_center()
            .rounded(px(4.))
            .text_size(px(10.5))
            .whitespace_nowrap()
            .cursor_pointer()
            .when(sure, |d| d.bg(theme::sunken()).text_color(theme::text()))
            .when(!sure, |d| d.text_color(theme::faint()))
            .hover(|s| s.bg(theme::border()).text_color(theme::ink()))
            .child(match sure {
                true => clip(label, 26),
                false => format!("{}?", clip(label, 26)),
            })
            .child(
                div()
                    .text_color(theme::muted())
                    .child(format!("{:.0}%", 100. * share)),
            )
            .tooltip(tip(clip(&hint.join(", "), 40)))
            .on_mouse_down(MouseButton::Left, swallow)
            .on_click(cx.listener(move |this, _, _, cx| this.rename(&called, cx)))
            .into_any_element()
    }

    fn gene_part(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let n = self.genes.len();
        let note = if n == 0 {
            "the markers".to_string()
        } else {
            n.to_string()
        };
        self.fold(
            Part::Genes,
            "part-genes",
            "Genes to plot",
            Some(note),
            cx,
            |this, cx| {
                let offered = this.offered_genes(cx);
                if this.genes.is_empty() {
                    return div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(theme::faint())
                                .child(format!("Dots, Heatmap, Matrix and Stacked draw the marker genes of each group. Press {} to search for genes and draw those.", theme::keys("⌘F"))),
                        )
                        .children(offered)
                        .into_any_element();
                }
                let chips: Vec<_> = this
                    .genes
                    .iter()
                    .enumerate()
                    .map(|(i, gene)| {
                        let (show, gone) = (gene.clone(), gene.clone());
                        div()
                            .flex()
                            .items_center()
                            .gap(px(1.))
                            .child(
                                chip(
                                    ("gene", i),
                                    clip(gene, 20),
                                    this.by.as_ref() == Some(gene),
                                )
                                .tooltip(tip(this.gene_tip()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.choose_gene(&show, cx)
                                })),
                            )
                            .child(
                                div()
                                    .id(("drop-gene", i))
                                    .debug_selector(move || format!("drop-gene-{i}"))
                                    .px(px(3.))
                                    .text_size(px(11.))
                                    .text_color(theme::faint())
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(theme::ink()))
                                    .child("×")
                                    .tooltip(tip("Remove this gene"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.drop_gene(&gone, cx)
                                    })),
                            )
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().flex().flex_wrap().gap(px(4.)).children(chips))
                    .children(offered)
                    .child(
                        div().flex().child(
                            secondary(
                                "clear-genes",
                                "Use marker genes",
                                "Back to the marker genes",
                            ).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.genes.clear();
                                    cx.notify();
                                }),
                            ),
                        ),
                    )
                    .into_any_element()
            },
        )
    }

    /// The genes that vary most, a press away.
    fn offered_genes(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let genes = suggest(self.info.as_ref()?, &self.genes, 10);
        if genes.is_empty() {
            return None;
        }
        let chips = genes.into_iter().enumerate().map(|(i, gene)| {
            chip(("offer", i), clip(&gene, 20), false)
                .debug_selector(move || format!("offer-{i}"))
                .tooltip(tip(self.gene_tip()))
                .on_click(cx.listener(move |this, _, _, cx| this.choose_gene(&gene, cx)))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(label("Most variable"))
                .child(div().flex().flex_wrap().gap(px(4.)).children(chips))
                .into_any_element(),
        )
    }

    fn column_part(&self, info: &Arc<Info>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let info = info.clone();
        self.fold(
            Part::Columns,
            "part-columns",
            "Cell metadata",
            Some(thousands(info.columns.len())),
            cx,
            move |this, cx| {
                div()
                    .flex()
                    .flex_col()
                    .children(info.columns.iter().enumerate().map(|(i, c)| {
                        let (name, usable) = (c.name.clone(), c.kind != Kind::Text);
                        div()
                            .id(("column", i))
                            .flex()
                            .items_center()
                            .justify_between()
                            .h(px(21.))
                            .mx(px(-6.))
                            .px(px(6.))
                            .rounded(px(5.))
                            .text_size(px(11.))
                            .when(this.by.as_ref() == Some(&c.name), |d| {
                                d.bg(theme::sunken()).text_color(theme::ink())
                            })
                            .when(usable, |d| {
                                d.cursor_pointer()
                                    .hover(|s| s.bg(theme::sunken()))
                                    .tooltip(tip(this.column_tip("Colour by this column")))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.show_column(name.clone(), cx)
                                    }))
                            })
                            .child(clip(&c.name, 32))
                            .child(label(column_note(c)))
                    }))
                    .into_any_element()
            },
        )
    }

    fn knob_row(&self, knob: Knob, cx: &mut Context<Self>) -> gpui::AnyElement {
        let editing = match &self.editing {
            Some((Editing::Knob(k), field, _)) if *k == knob => Some(field.clone()),
            _ => None,
        };
        let button = |up: bool| {
            let id = format!("{}-{}", knob.id(), if up { "more" } else { "less" });
            let selector = id.clone();
            div()
                .id(gpui::ElementId::from(SharedString::from(id)))
                .debug_selector(move || selector)
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .text_size(px(12.))
                .text_color(theme::muted())
                .cursor_pointer()
                .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                .child(if up { "+" } else { "−" })
        };
        let off = knob.get(&self.params).is_none();
        div()
            .flex()
            .items_center()
            .h(px(24.))
            .id(SharedString::from(format!("{}-name", knob.id())))
            .tooltip(tip(knob.tip()))
            .child(
                div()
                    .flex_1()
                    .text_size(px(11.))
                    .text_color(theme::text())
                    .child(knob.label()),
            )
            .child(button(false).on_click(cx.listener(move |t, _, _, cx| t.turn(knob, false, cx))))
            .child(match editing {
                Some(field) => div()
                    .w(px(54.))
                    .px(px(4.))
                    .rounded(px(4.))
                    .bg(theme::surface())
                    .border_1()
                    .border_color(theme::border_focus())
                    .font_family(theme::MONO)
                    .text_size(px(10.5))
                    .child(field)
                    .into_any_element(),
                None => div()
                    .id(SharedString::from(format!("{}-value", knob.id())))
                    .debug_selector(move || format!("{}-value", knob.id()))
                    .w(px(54.))
                    .flex()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::sunken()))
                    .font_family(theme::MONO)
                    .text_size(px(10.5))
                    .text_color(if off { theme::faint() } else { theme::ink() })
                    .child(knob.show(&self.params))
                    .tooltip(tip("Type a number"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.finish_editing(cx);
                        this.edit(Editing::Knob(knob), window, cx)
                    }))
                    .into_any_element(),
            })
            .child(button(true).on_click(cx.listener(move |t, _, _, cx| t.turn(knob, true, cx))))
            .into_any_element()
    }

    /// What is done with the doublets, once they are looked for.
    fn doublet_part(&self, info: &Info, cx: &mut Context<Self>) -> impl IntoElement {
        let remove = self.params.remove_doublets;
        div()
            .ml(px(5.))
            .pl(px(9.))
            .border_l_1()
            .border_color(theme::border())
            .flex()
            .flex_col()
            .child(
                setting_row(
                    "Remove doublets",
                    "remove-doublets-name",
                    "Off only marks them",
                )
                .child(
                    div()
                        .id("remove-doublets")
                        .debug_selector(|| "remove-doublets".into())
                        .cursor_pointer()
                        .child(toggle(remove))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let params = Params {
                                remove_doublets: !remove,
                                ..this.params.clone()
                            };
                            this.set_params(params, cx)
                        })),
                ),
            )
            .when(!info.batches.is_empty(), |d| {
                d.child(
                    setting_row(
                        "Sample column",
                        "doublet-batch-name",
                        "Doublets are found within each sample",
                    )
                    .child(self.batch_choices(
                        Dropdown::DoubletBatch,
                        "doublet-batch",
                        "all cells",
                        info,
                        |p| &mut p.doublet_batch,
                        cx,
                    )),
                )
            })
    }

    /// The columns that could say which sample a cell is from, for a setting that takes one
    /// of them or `none`.
    fn batch_choices(
        &self,
        which: Dropdown,
        selector: &'static str,
        none: &'static str,
        info: &Info,
        setting: fn(&mut Params) -> &mut Option<String>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let chosen = setting(&mut self.params.clone()).clone();
        let name = |c: &Option<String>| c.as_ref().map_or(none.into(), |c| clip(c, 18));
        let columns = info.batches.iter().cloned().map(Some);
        let choices = std::iter::once(None).chain(columns).collect::<Vec<_>>();
        let names = choices.iter().map(name).collect();
        let now = choices.iter().position(|c| *c == chosen);
        self.small_menu(
            which,
            selector,
            name(&chosen),
            names,
            now,
            cx,
            move |this, i, cx| {
                let mut params = this.params.clone();
                *setting(&mut params) = choices[i].clone();
                this.set_params(params, cx)
            },
        )
    }

    /// The tests groups can be compared by.
    fn test_choices(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let test = &cx.global::<Settings>().test;
        let now = TESTS.iter().position(|(key, _)| key == test);
        let name = now.map_or(test.clone(), |i| TESTS[i].1.into());
        let names = TESTS.map(|(_, name)| name.into()).to_vec();
        self.small_menu(
            Dropdown::Test,
            "test",
            name,
            names,
            now,
            cx,
            |this, i, cx| {
                let listed = this.markers.is_some();
                this.change_settings(cx, |s| s.test = TESTS[i].0.into());
                if listed {
                    this.find_markers(cx);
                }
            },
        )
    }

    /// A small button that says what is chosen, with a menu of what else can be.
    #[allow(clippy::too_many_arguments)]
    fn small_menu(
        &self,
        which: Dropdown,
        selector: &'static str,
        shown: String,
        names: Vec<String>,
        now: Option<usize>,
        cx: &mut Context<Self>,
        choose: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let choose = std::rc::Rc::new(choose);
        let list = (self.open == Some(which)).then(|| {
            let items = names.into_iter().enumerate().map(|(i, name)| {
                let id = format!("{selector}-{i}");
                let (place, choose) = (id.clone(), choose.clone());
                item(SharedString::from(id), name, now == Some(i))
                    .debug_selector(move || place)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open = None;
                        choose(this, i, cx)
                    }))
            });
            let card = menu(170.).relative().top_0().left_0().child(
                div()
                    .id("small-menu")
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .children(items),
            );
            self.closing(card, cx)
        });
        div()
            .relative()
            .child(
                div()
                    .id(selector)
                    .debug_selector(move || selector.into())
                    .px(px(6.))
                    .py(px(1.5))
                    .rounded(px(4.))
                    .text_size(px(10.5))
                    .text_color(theme::ink())
                    .bg(theme::sunken())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::border()))
                    .on_mouse_down(MouseButton::Left, swallow)
                    .child(format!("{shown} ▾"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.finish_editing(cx);
                        this.toggle(which, cx)
                    })),
            )
            .children(list.map(|list| hang(list, false)))
    }

    /// A menu for a setting that is one of a few names.
    fn named_choices(
        &self,
        which: Dropdown,
        selector: &'static str,
        all: &'static [(&'static str, &'static str)],
        setting: fn(&mut Params) -> &mut String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let chosen = setting(&mut self.params.clone()).clone();
        let now = all.iter().position(|(key, _)| *key == chosen);
        let names = all.iter().map(|(_, name)| name.to_string()).collect();
        let shown = label_of(all, &chosen);
        self.small_menu(
            which,
            selector,
            shown,
            names,
            now,
            cx,
            move |this, i, cx| {
                let mut params = this.params.clone();
                *setting(&mut params) = all[i].0.into();
                this.set_params(params, cx)
            },
        )
    }

    fn panel(&self, focused: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let sections = match &self.info {
            Some(info) => self.sections(info, cx),
            None if self.busy.is_some() => Vec::new(),
            None => vec![self.examples(cx)],
        };
        let status = self.status(cx);
        let inner = self.panel_width - 40.;
        div()
            .id("side")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(16.))
            .pt(px(20.))
            .w(px(self.panel_width))
            .h_full()
            .bg(theme::surface())
            .child(self.masthead(cx))
            .when(self.info.is_none() && self.turning.is_none(), |d| {
                d.child(self.path_field(focused, cx))
            })
            .child(
                div()
                    .id("panel")
                    .track_scroll(&self.side)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w(px(inner + 40.))
                            .px(px(20.))
                            .pb(px(24.))
                            .flex()
                            .flex_col()
                            .children(status.map(|s| div().pb(px(12.)).child(s)))
                            .children(sections),
                    ),
            )
    }

    /// The line between the panel and the view, which can be dragged to give one more
    /// room and the other less. A double-click puts it back.
    fn divider(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let grip = div()
            .id("divider")
            .debug_selector(|| "divider".into())
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-3.))
            .w(px(7.))
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count >= 2 {
                        theme::set_side_width(theme::SIDE_WIDTH);
                        settings::change(cx, |_| {});
                        cx.notify();
                        return;
                    }
                    this.resizing = true;
                }),
            );
        div()
            .relative()
            .flex_none()
            .bg(if self.resizing {
                theme::faint()
            } else {
                theme::border()
            })
            .h_full()
            .w(px(1.))
            .child(grip)
    }
}

/// What a setting is called in the window, or its own name where that is not known.
fn label_of(all: &[(&str, &str)], key: &str) -> String {
    let known = all.iter().find(|(k, _)| *k == key);
    known.map_or(key, |(_, name)| name).to_string()
}

/// The name of a setting, with room for what sets it at the right. What it is about is said
/// anywhere on the row.
fn setting_row(
    name: &'static str,
    id: &'static str,
    about: &'static str,
) -> gpui::Stateful<gpui::Div> {
    let row = div().flex().items_center().h(px(24.)).id(id);
    row.tooltip(tip(about)).child(
        div()
            .flex_1()
            .text_size(px(11.))
            .text_color(theme::text())
            .child(name),
    )
}

fn column_note(c: &Column) -> String {
    match c.kind {
        Kind::Groups => format!("{} groups", c.groups.unwrap_or(0)),
        Kind::Numbers => "number".into(),
        Kind::Text => "text".into(),
    }
}

// ---------------------------------------------------------------------------
// The stage
// ---------------------------------------------------------------------------

impl Viewer {
    /// The panel at the right: what can be changed of the plot shown.
    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .debug_selector(|| "sidebar".into())
            .flex_none()
            .w(px(SIDEBAR))
            .h_full()
            .pt(px(10.))
            .flex()
            .flex_col()
            .bg(theme::surface())
            .border_l_1()
            .border_color(theme::border())
            .child(self.adjustments(cx))
    }

    /// Everything that can be changed of the plot shown: its layers, scales, labels and
    /// theme, as the engine lists them for it.
    fn adjustments(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = self.chosen_panel();
        let name = match panel {
            Some(i) => grid::look_name(&self.grid[i]),
            None => grid::look_name(&self.look(cx)),
        };
        let in_grid = self.view == View::Grid;
        let of_view = self.options.as_ref().filter(|(v, _)| *v == self.view);
        let sections: Option<Vec<Section>> = match panel {
            Some(i) => of_view.and(self.panel_options.get(i).cloned()),
            None => of_view.map(|(_, sections)| sections.to_vec()),
        };
        let mut parts: Vec<gpui::AnyElement> = Vec::new();
        if in_grid {
            parts.push(self.grid_list(cx));
        }
        if sections.is_none() && !(in_grid && self.grid.is_empty()) {
            parts.push(
                label("What can be changed is listed once the plot is drawn").into_any_element(),
            );
        }
        let sections = sections.unwrap_or_default();
        let shelves: Vec<Shelf> = Shelf::ALL
            .into_iter()
            .filter(|shelf| sections.iter().any(|s| s.shelf == *shelf))
            .collect();
        // One this plot has nothing on is chosen again with a plot that has.
        let shelf = match shelves.contains(&self.shelf) {
            true => self.shelf,
            false => shelves.first().copied().unwrap_or_default(),
        };
        let tabs = shelves
            .iter()
            .map(|s| self.shelf_tab(*s, shelf, &sections, cx));
        let tabs: Vec<_> = tabs.collect();
        for (i, section) in sections.iter().enumerate() {
            if section.shelf != shelf {
                continue;
            }
            parts.push(
                div()
                    .flex()
                    .flex_col()
                    // The tab says it already where it is called the same.
                    .when(section.title != shelf.name(), |d| {
                        d.child(
                            div()
                                .pb(px(2.))
                                .text_size(px(10.))
                                .text_color(theme::muted())
                                .child(section.title.clone()),
                        )
                    })
                    .children(
                        section
                            .options
                            .iter()
                            .enumerate()
                            .map(|(j, o)| self.option_row(o, (i, j), cx)),
                    )
                    .into_any_element(),
            );
        }
        if shelf == Shelf::Plot {
            parts.extend(self.hidden_genes(cx));
        }
        let changed = self.changes(true).is_some_and(|t| !t.is_empty());
        // What is drawn stands out from what it is drawn by.
        let name = clip(&name, if changed { 26 } else { 32 });
        let (drawn, by) = match name.split_once(" · ") {
            Some((drawn, by)) => (drawn.to_string(), Some(format!("· {by}"))),
            None => (name, None),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(16.))
                    .h(px(24.))
                    .mb(px(10.))
                    .child(
                        div()
                            .flex()
                            .gap(px(4.))
                            .whitespace_nowrap()
                            .text_size(px(14.))
                            .text_color(theme::ink())
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(drawn))
                            .children(by.map(|by| div().text_color(theme::muted()).child(by))),
                    )
                    .when(changed, |d| {
                        d.child(
                            div()
                                .id("untune")
                                .debug_selector(|| "untune".into())
                                .px(px(5.))
                                .rounded(px(4.))
                                .text_size(px(10.5))
                                .text_color(theme::muted())
                                .cursor_pointer()
                                .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                                .child("Reset all")
                                .tooltip(tip("Reset every setting"))
                                .on_click(cx.listener(|this, _, _, cx| this.untune(cx))),
                        )
                    }),
            )
            .when(!tabs.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(16.))
                        .px(px(16.))
                        .mb(px(14.))
                        .border_b_1()
                        .border_color(theme::border())
                        .children(tabs),
                )
            })
            .child(
                div()
                    // Each keeps the place it was scrolled to.
                    .id(("adjustments", shelf as usize))
                    .debug_selector(|| "adjustments".into())
                    .flex_1()
                    .min_h_0()
                    .px(px(16.))
                    .pb(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .overflow_y_scroll()
                    .children(parts),
            )
    }

    /// A small tab of the panel, with a dot where something on it was changed.
    fn shelf_tab(
        &self,
        shelf: Shelf,
        chosen: Shelf,
        sections: &[Section],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on_it = || {
            let of_shelf = sections.iter().filter(move |s| s.shelf == shelf);
            of_shelf.flat_map(|s| &s.options)
        };
        let changed = on_it().any(|o| *self.tuned(o) != o.default);
        let trouble = on_it().any(|o| o.trouble.is_some() && *self.tuned(o) != o.default);
        let id = format!("shelf-{}", shelf.name());
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id)
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(28.))
            // Its line lies on that of the strip.
            .mb(px(-1.))
            .border_b_2()
            .border_color(gpui::transparent_black())
            .text_size(px(11.5))
            .text_color(theme::muted())
            .cursor_pointer()
            .when(shelf == chosen, |d| {
                d.border_color(theme::ink()).text_color(theme::ink())
            })
            .hover(|s| s.text_color(theme::ink()))
            .child(shelf.name())
            .when(changed, |d| {
                d.child(div().size(px(4.)).rounded_full().bg(if trouble {
                    theme::danger()
                } else {
                    theme::muted()
                }))
            })
            .tooltip(tip(shelf.about()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.finish_editing(cx);
                this.open = None;
                this.shelf = shelf;
                cx.notify();
            }))
    }

    /// An option: its name, which puts it back where it was changed, and what sets it.
    fn option_row(
        &self,
        o: &Opt,
        place: (usize, usize),
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if o.kind == OptKind::Code {
            return self.code_row(o, cx).into_any_element();
        }
        if o.kind == OptKind::Names {
            return self.names_row(o, cx).into_any_element();
        }
        let value = self.tuned(o).clone();
        let changed = value != o.default;
        let id = |what: &str| SharedString::from(format!("{what}-{}", o.key));
        let named = |d: gpui::Div, what: &str| {
            let id = id(what);
            let selector = id.to_string();
            d.id(id).debug_selector(move || selector)
        };
        let back = o.clone();
        let name = named(div(), "option-name")
            .flex_1()
            .min_w_0()
            .text_size(px(11.))
            .text_color(theme::text())
            .when(changed, |d| {
                d.text_color(theme::ink())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .tooltip(tip("Click to reset"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editing = None;
                        this.tune(&back, back.default.clone(), cx)
                    }))
            })
            .child(o.label.clone());
        let editing = match &self.editing {
            Some((Editing::Option(e), field, _)) if e.key == o.key => Some(field.clone()),
            _ => None,
        };
        let control = match o.kind {
            OptKind::Switch => {
                let (on, option) = (value == true, o.clone());
                named(div(), "option")
                    .cursor_pointer()
                    .child(toggle(on))
                    .on_click(cx.listener(move |this, _, _, cx| this.tune(&option, json!(!on), cx)))
                    .into_any_element()
            }
            OptKind::Choice => self.option_choices(o, &value, place, cx),
            OptKind::Number | OptKind::Text | OptKind::Color | OptKind::Code | OptKind::Names => {
                let wide = match (o.kind, o.step) {
                    (OptKind::Text, _) => 170.,
                    (OptKind::Color, _) => 62.,
                    (_, Some(_)) => 44.,
                    _ => 80.,
                };
                let said = o.show(&value);
                let option = o.clone();
                let field = match editing {
                    Some(field) => div()
                        .w(px(wide))
                        .px(px(4.))
                        .rounded(px(4.))
                        .bg(theme::surface())
                        .border_1()
                        .border_color(theme::border_focus())
                        .overflow_hidden()
                        .text_size(px(10.5))
                        .child(field)
                        .into_any_element(),
                    None => named(div(), "option")
                        .w(px(wide))
                        .h(px(18.))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .cursor_text()
                        .text_size(px(10.5))
                        .when(o.kind != OptKind::Text, |d| {
                            d.justify_center().font_family(theme::MONO)
                        })
                        // What is only typed looks like somewhere to type.
                        .when(o.step.is_none(), |d| {
                            d.border_1().border_color(theme::border())
                        })
                        .hover(|s| s.bg(theme::sunken()))
                        .text_color(if value.is_null() {
                            theme::faint()
                        } else {
                            theme::ink()
                        })
                        .child(clip(&said, 28))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.finish_editing(cx);
                            this.edit(Editing::Option(Box::new(option.clone())), window, cx)
                        }))
                        .into_any_element(),
                };
                let button = |up: bool| {
                    let (option, value) = (o.clone(), value.clone());
                    named(div(), if up { "more" } else { "less" })
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .text_size(px(12.))
                        .text_color(theme::muted())
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                        .child(if up { "+" } else { "−" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.editing = None;
                            this.tune(&option, option.stepped(&value, up), cx)
                        }))
                };
                let steps = o.step.is_some();
                div()
                    .flex()
                    .items_center()
                    .when(steps, |d| d.child(button(false)))
                    .child(field)
                    .when(steps, |d| d.child(button(true)))
                    .when(o.kind == OptKind::Color, |d| {
                        d.gap(px(5.))
                            .child(self.option_colors(o, &value, place, cx))
                    })
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .h(px(24.))
            // Said anywhere on the row, so of the buttons in it too.
            .id(id("option-row"))
            .when_some(o.about.clone(), |d, about| d.tooltip(tip(about)))
            // What belongs to a layer is set in under it.
            .when(o.under.is_some(), |d| {
                d.ml(px(5.))
                    .pl(px(9.))
                    .border_l_1()
                    .border_color(theme::border())
            })
            .child(name)
            .child(div().flex_none().child(control))
            .into_any_element()
    }

    /// Somewhere to type Python, over the width of the panel, with what is wrong with it.
    fn code_row(&self, o: &Opt, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.tuned(o).clone();
        let text = value.as_str().map(String::from);
        let hint = o.unset.clone().unwrap_or_default();
        let field = div()
            .w_full()
            .h(px(24.))
            .px(px(6.))
            .flex()
            .items_center()
            .rounded(px(4.))
            .border_1()
            .overflow_hidden()
            .whitespace_nowrap()
            .font_family(theme::MONO)
            .text_size(px(10.));
        let field = match &self.editing {
            Some((Editing::Option(e), input, _)) if e.key == o.key => field
                .border_color(theme::border_focus())
                .child(div().w_full().child(input.clone()))
                .into_any_element(),
            _ => {
                let (id, option) = (format!("option-{}", o.key), o.clone());
                field
                    .id(SharedString::from(id.clone()))
                    .debug_selector(move || id)
                    .border_color(theme::border())
                    .cursor_text()
                    .hover(|s| s.bg(theme::sunken()))
                    .text_color(if text.is_some() {
                        theme::ink()
                    } else {
                        theme::faint()
                    })
                    .child(text.clone().unwrap_or(hint))
                    .tooltip(tip("Type Python"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.finish_editing(cx);
                        this.edit(Editing::Option(Box::new(option.clone())), window, cx)
                    }))
                    .into_any_element()
            }
        };
        let wrong = o.trouble.clone().filter(|_| text.is_some());
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(3.))
            .py(px(4.))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(theme::text())
                    .when(text.is_some(), |d| {
                        d.text_color(theme::ink())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .flex()
                    .justify_between()
                    .child(o.label.clone())
                    .when(o.key == "layers", |d| {
                        d.child(
                            div()
                                .id("start-adding")
                                .debug_selector(|| "start-adding".into())
                                .px(px(5.))
                                .rounded(px(4.))
                                .text_color(theme::muted())
                                .cursor_pointer()
                                .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                                .child("+")
                                .tooltip(tip("Add a layer, scale or theme"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.start_adding(window, cx)
                                    }),
                                ),
                        )
                    }),
            )
            .children(self.added(o, cx))
            .child(field)
            .children(wrong.map(|why| {
                let id = format!("trouble-{}", o.key);
                trouble(why).debug_selector(move || id)
            }))
    }

    /// A colour, which opens those at hand.
    fn option_colors(
        &self,
        o: &Opt,
        value: &Value,
        place: (usize, usize),
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let which = Dropdown::Option(place.0, place.1);
        let square = |color: Option<&str>| {
            let color = color.and_then(|c| gpui::Rgba::try_from(c).ok());
            div()
                .size(px(16.))
                .rounded(px(4.))
                .border_1()
                .border_color(theme::border())
                .cursor_pointer()
                .hover(|s| s.border_color(theme::ink()))
                .when(color.is_none(), |d| d.bg(theme::sunken()))
                .when_some(color, |d, color| d.bg(color))
        };
        let list = (self.open == Some(which)).then(|| {
            let squares = o.choices.iter().enumerate().map(|(i, c)| {
                let (option, to) = (o.clone(), c.value.clone());
                let id = format!("color-{}-{i}", o.key);
                square(c.value.as_str())
                    .size(px(22.))
                    .id(SharedString::from(id.clone()))
                    .debug_selector(move || id)
                    .tooltip(tip(c.name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open = None;
                        this.tune(&option, to.clone(), cx)
                    }))
            });
            let card = menu(172.).relative().top_0().left_0().child(
                div()
                    .p(px(4.))
                    .flex()
                    .flex_wrap()
                    .gap(px(5.))
                    .children(squares),
            );
            self.closing(card, cx)
        });
        let selector = format!("colors-{}", o.key);
        div()
            .relative()
            .child(
                square(value.as_str())
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .on_mouse_down(MouseButton::Left, swallow)
                    .when(self.open != Some(which), |d| {
                        d.tooltip(tip("Pick a colour"))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.finish_editing(cx);
                        this.toggle(which, cx)
                    })),
            )
            .children(list.map(|list| hang(list, false)))
            .into_any_element()
    }

    fn option_choices(
        &self,
        o: &Opt,
        value: &Value,
        place: (usize, usize),
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let which = Dropdown::Option(place.0, place.1);
        let open = self.open == Some(which);
        let list = open.then(|| {
            let items = o.choices.iter().enumerate().map(|(i, c)| {
                let (option, to) = (o.clone(), c.value.clone());
                let id = SharedString::from(format!("choice-{}-{i}", o.key));
                item(id, clip(&c.name, 24), c.value == *value).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.open = None;
                        this.tune(&option, to.clone(), cx)
                    },
                ))
            });
            let card = menu(170.).relative().top_0().left_0().child(
                div()
                    .id("option-choices")
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .children(items),
            );
            self.closing(card, cx)
        });
        let selector = format!("option-{}", o.key);
        div()
            .relative()
            .child(
                div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector)
                    .px(px(6.))
                    .py(px(1.5))
                    .rounded(px(4.))
                    .text_size(px(10.5))
                    .text_color(theme::ink())
                    .bg(theme::sunken())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::border()))
                    .on_mouse_down(MouseButton::Left, swallow)
                    .child(format!("{} ▾", clip(&o.show(value), 22)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.finish_editing(cx);
                        this.toggle(which, cx)
                    })),
            )
            .children(list.map(|list| hang(list, false)))
            .into_any_element()
    }

    fn pill_with_menu(
        &self,
        which: Dropdown,
        id: &'static str,
        name: String,
        says: impl Into<SharedString>,
        cx: &mut Context<Self>,
        list: impl FnOnce(&Self, &mut Context<Self>) -> Vec<gpui::AnyElement>,
    ) -> gpui::AnyElement {
        let open = self.open == Some(which);
        let list = open.then(|| {
            let items = list(self, cx);
            let wide = if [Dropdown::Report, Dropdown::Plots].contains(&which) {
                330.
            } else {
                230.
            };
            let card = menu(wide).relative().top_0().left_0().child(
                div()
                    .id("menu-items")
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .max_h(px(400.))
                    .overflow_y_scroll()
                    .children(items),
            );
            self.closing(card, cx)
        });
        div()
            .relative()
            .child(
                pill(id, name, false, says)
                    .debug_selector(move || id.into())
                    .when(open, |d| d.bg(theme::sunken()).text_color(theme::ink()))
                    // The menu closes on a press outside it, which this is too: it
                    // would close and open again.
                    .on_mouse_down(MouseButton::Left, swallow)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(which, cx))),
            )
            .children(list.map(|list| hang(list, true)))
            .into_any_element()
    }

    /// What is on or off of a plot, as small buttons in its upper right corner.
    fn switches(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let button = |id: SharedString,
                      icon: &'static str,
                      on: bool,
                      name: SharedString,
                      says: SharedString| {
            let selector = id.clone();
            let color = if on { theme::on_ink() } else { theme::muted() };
            div()
                .id(id)
                .debug_selector(move || selector.into())
                .flex()
                .items_center()
                .justify_center()
                .size(px(SWITCH))
                .rounded(px(5.))
                .cursor_pointer()
                .when(on, |d| d.bg(theme::ink()))
                .when(!on, |d| d.hover(|s| s.bg(theme::sunken())))
                .tooltip(named_tip(name, says))
                // Not a press on the plot, which would be dragged.
                .on_mouse_down(MouseButton::Left, swallow)
                .child(crate::icons::icon(icon, 14., color))
        };
        let (labels, arrows) = (self.has_names(cx), cx.global::<Settings>().arrows);
        let mut out = Vec::new();
        // In 3D there are only points, which know no pointer and no names.
        let deep = self.seen_from().is_some();
        if self.view == View::Embedding && self.names_cells() && !deep {
            out.push(
                button(
                    "labels".into(),
                    "names",
                    labels,
                    "Names on cells".into(),
                    "Write the group names".into(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.turn_names(cx)))
                .into_any_element(),
            );
        }
        // Between the names, which only groups have, and those that every map has: so none moves.
        for (key, icon) in OVER {
            let Some(o) = self.option(key).filter(|o| o.kind == OptKind::Switch) else {
                continue;
            };
            let on = self.tuned(o) == &json!(true);
            let says = o.about.clone().unwrap_or_default();
            let id = format!("over-{key}").into();
            let o = o.clone();
            out.push(
                button(id, icon, on, o.label.clone().into(), says.into())
                    .on_click(cx.listener(move |this, _, _, cx| this.tune(&o, json!(!on), cx)))
                    .into_any_element(),
            );
        }
        if self.view.on_cells() && !deep {
            out.push(
                button(
                    "arrows".into(),
                    "arrows",
                    arrows,
                    "Arrow axes".into(),
                    "Small arrows in the corner".into(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_settings(cx, |s| s.arrows = !arrows)
                }))
                .into_any_element(),
            );
        }
        if self.can_pick() {
            out.push(
                button(
                    "pick-cells".into(),
                    "select",
                    self.picking,
                    "Select cells".into(),
                    "Draw around them, or hold ⇧".into(),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.picking = !this.picking;
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        out
    }

    /// The row under the plot: what this view can be asked to do.
    fn controls(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let info = self.info.clone()?;
        let mut pills: Vec<gpui::AnyElement> = Vec::new();
        // What is there for every plot comes first, so that the rest moves nothing.
        let fit = self.fit(window, cx);
        if self.analysing {
            pills.push(self.plots(&info, fit, cx));
            pills.extend(self.report(fit, cx));
        }
        let always = pills.len();
        let words = self.bar_words(cx);
        // The name of a pill with what is chosen, and what is said of it.
        let said = |which: Dropdown, about: &'static str| {
            let of = words.iter().find(|w| w.which == which);
            let full = of.map(|w| w.full()).unwrap_or_default();
            match of {
                Some(w) if fit != bar::Fit::Whole => (format!("{} ▾", w.what), full.into()),
                _ => (format!("{full} ▾"), SharedString::from(about)),
            }
        };
        let columns = |kinds: &'static [Kind]| {
            info.columns
                .iter()
                .filter(|c| kinds.contains(&c.kind))
                .cloned()
                .collect::<Vec<_>>()
        };
        if self.view == View::Embedding {
            let columns = columns(&[Kind::Groups, Kind::Numbers]);
            let (name, says) = said(Dropdown::By, "Group, measure or gene");
            pills.push(self.pill_with_menu(
                Dropdown::By,
                "color-by",
                name,
                says,
                cx,
                |this, cx| {
                    let genes = this.genes.iter().map(|g| (g.clone(), "gene".to_string()));
                    columns
                        .iter()
                        .map(|c| (c.name.clone(), column_note(c)))
                        .chain(genes)
                        .enumerate()
                        .map(|(i, (name, note))| {
                            let on = this.by.as_ref() == Some(&name);
                            item(("by", i), clip(&name, 24), on)
                                .child(label(note))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.color_by(name.clone(), cx)
                                }))
                                .into_any_element()
                        })
                        .collect()
                },
            ));
        }
        if self.view.takes_group() {
            let columns = columns(&[Kind::Groups]);
            let (name, says) = said(Dropdown::GroupBy, "Groups to show");
            pills.push(self.pill_with_menu(
                Dropdown::GroupBy,
                "group-by",
                name,
                says,
                cx,
                |this, cx| {
                    columns
                        .iter()
                        .enumerate()
                        .map(|(i, c)| {
                            let name = c.name.clone();
                            item(
                                ("grouping", i),
                                clip(&c.name, 24),
                                this.grouping.as_ref() == Some(&c.name),
                            )
                            .child(label(column_note(c)))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.group_by(name.clone(), cx)),
                            )
                            .into_any_element()
                        })
                        .collect()
                },
            ));
        }
        if matches!(self.view, View::Volcano | View::Conditions) {
            let (name, says) = said(Dropdown::Chosen, "Group to look at");
            pills.push(self.pill_with_menu(
                Dropdown::Chosen,
                "chosen",
                name,
                says,
                cx,
                |this, cx| {
                    this.groups
                        .iter()
                        .enumerate()
                        .map(|(i, g)| {
                            let name = g.name.clone();
                            item(
                                ("chosen", i),
                                clip(&g.name, 28),
                                this.chosen.as_ref() == Some(&g.name),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.compare(name.clone());
                                this.open = None;
                                cx.notify();
                            }))
                            .into_any_element()
                        })
                        .collect()
                },
            ));
        }
        if self.view == View::Volcano && self.groups.len() > 1 {
            let (name, says) = said(Dropdown::Against, "Group to compare with");
            pills.push(self.pill_with_menu(
                Dropdown::Against,
                "against",
                name,
                says,
                cx,
                |this, cx| {
                    let others = this
                        .groups
                        .iter()
                        .map(|g| Some(g.name.clone()))
                        .filter(|g| *g != this.chosen);
                    std::iter::once(None)
                        .chain(others)
                        .enumerate()
                        .map(|(i, name)| {
                            let shown = name.as_deref().unwrap_or("The rest");
                            item(("against", i), clip(shown, 28), this.against == name)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.against = name.clone();
                                    this.open = None;
                                    cx.notify();
                                }))
                                .into_any_element()
                        })
                        .collect()
                },
            ));
        }
        let (groups, numbers) = self.colors();
        if groups || numbers {
            let (name, says) = said(Dropdown::Palette, "Colours of the plot");
            pills.push(self.pill_with_menu(
                Dropdown::Palette,
                "palette",
                name,
                says,
                cx,
                |this, cx| this.palette_items(cx),
            ));
        }
        if self.taken.is_some() {
            pills.push(
                pill("to-grid", "Return to grid", true, "Put it back in the grid")
                    .debug_selector(|| "to-grid".into())
                    .on_click(cx.listener(|this, _, _, cx| this.put_in_grid(cx)))
                    .into_any_element(),
            );
        }
        if !self.analysing && !self.is_empty() && self.taken.is_none() {
            pills.push(self.layout_button(cx));
            if self.is_squeezed().is_some() {
                pills.push(self.shape_button(cx));
            }
        }
        if !theme::sidebar() {
            pills.push(
                pill("adjust", "Adjust", false, "Adjust the plot")
                    .debug_selector(|| "adjust".into())
                    .on_click(cx.listener(|_, _, window, cx| {
                        window.dispatch_action(Box::new(crate::ui::workspace::AdjustPlot), cx)
                    }))
                    .into_any_element(),
            );
        }
        if (self.zoom - 1.).abs() > 0.001 {
            pills.push(
                pill(
                    "reset-zoom",
                    if fit == bar::Fit::Least {
                        format!("{:.1}×", self.zoom)
                    } else {
                        format!("{:.1}× · Reset", self.zoom)
                    },
                    false,
                    "Reset the zoom",
                )
                .debug_selector(|| "reset-zoom".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.reset_zoom();
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        if pills.is_empty() {
            return None;
        }
        if always > 0 && pills.len() > always && fit != bar::Fit::Least {
            let line = div().flex_none().mx(px(4.)).w(px(1.)).h(px(16.));
            pills.insert(always, line.bg(theme::border()).into_any_element());
        }
        // The plot keeps clear of them. Not while it is magnified, when there is a pill more
        // and the plot goes under them anyway.
        let whole = (self.zoom - 1.).abs() < 0.001 && self.pan == Point::default();
        let (known, this) = (self.pills.clone(), cx.entity());
        let measure = canvas(
            move |bounds, _, cx| {
                if whole && known.replace(bounds.size.height) != bounds.size.height {
                    cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, _, _, _| {},
        );
        Some(
            div()
                .child(measure.absolute().size_full())
                .absolute()
                .bottom(px(10.))
                .left(px(16.))
                .right(px(16.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(5.))
                .children(self.pager(cx))
                .child(
                    group(pills)
                        .debug_selector(|| "bar".into())
                        // It begins at the left, so the icons are where they were, whatever the
                        // plot has beside them.
                        .when(self.analysing, |d| {
                            let mut d = d.justify_start().flex_wrap_reverse();
                            d.style().align_self = Some(gpui::AlignItems::FlexStart);
                            d
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                ),
        )
    }

    fn working(&self, busy: &Busy, cx: &mut Context<Self>) -> impl IntoElement {
        let log: Vec<SharedString> = busy.log.iter().rev().take(6).rev().cloned().collect();
        div()
            .absolute()
            .inset_0()
            .bg(theme::paper())
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .debug_selector(|| "working".into())
                    .w(px(if busy.code.is_some() { 540. } else { 430. }))
                    .max_w(relative(0.92))
                    .flex()
                    .flex_col()
                    .gap(px(11.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(theme::ink())
                                    .child(busy.title.clone()),
                            )
                            .child(busy.progress.far()),
                    )
                    .child(busy.progress.bar())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.))
                            .h(px(20.))
                            .child(
                                div()
                                    .font_family(theme::MONO)
                                    .text_size(px(10.5))
                                    .text_color(theme::muted())
                                    .child(clip(&busy.progress.text, 58)),
                            )
                            .child(
                                div()
                                    .id("stop")
                                    .debug_selector(|| "stop".into())
                                    .px(px(7.))
                                    .py(px(2.))
                                    .rounded(px(5.))
                                    .text_size(px(11.))
                                    .text_color(theme::muted())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                                    .child("Stop")
                                    .tooltip(tip("Stop the analysis"))
                                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .font_family(theme::MONO)
                            .text_size(px(10.))
                            .text_color(theme::faint())
                            .children(log.into_iter().map(|line| div().child(clip(&line, 68)))),
                    )
                    .children(
                        busy.code
                            .as_ref()
                            .map(|c| crate::ui::code::block("running-code", c, 10., false)),
                    ),
            )
    }

    fn hover_card(&self, window: &Window) -> Option<gpui::AnyElement> {
        let (said, at) = self
            .hover
            .as_ref()
            .filter(|(tip, _)| !tip.lines.is_empty())?;
        let stage = self.stage_size(window);
        let top = crate::ui::workspace::TOP;
        let at = *at - point(px(self.aside()), px(top));
        let mut tip = div().absolute();
        tip = if at.x > stage.width * 0.6 {
            tip.right(stage.width - at.x + px(14.))
        } else {
            tip.left(at.x + px(14.))
        };
        tip = if at.y < stage.height * 0.7 {
            tip.top(at.y + px(14.))
        } else {
            tip.bottom(stage.height - at.y + px(14.))
        };
        Some(
            tip.child(
                div()
                    .debug_selector(|| "hover".into())
                    .flex()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .bg(theme::surface())
                    .border_1()
                    .border_color(theme::border())
                    .shadow_md()
                    // The colour of the mark, as tall as what is said of it.
                    .children(said.color.map(|color| {
                        div()
                            .flex_none()
                            .w(px(4.))
                            .rounded(px(2.))
                            .bg(gpui::rgb(color))
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .children(said.lines.iter().map(|(name, value)| {
                                div()
                                    .flex()
                                    .items_baseline()
                                    // The values make a column of their own, at the right.
                                    .justify_between()
                                    .gap(px(16.))
                                    .child(
                                        div()
                                            .text_size(px(10.))
                                            .text_color(theme::muted())
                                            .child(clip(name, 28)),
                                    )
                                    .child(
                                        div()
                                            .font_family(theme::MONO)
                                            .text_size(px(10.5))
                                            .text_color(theme::ink())
                                            .child(clip(value, 36)),
                                    )
                            })),
                    ),
            )
            .into_any_element(),
        )
    }

    fn message(lines: Vec<SharedString>) -> impl IntoElement {
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .children(lines.into_iter().enumerate().map(|(i, line)| {
                div()
                    .max_w(px(440.))
                    .text_size(px(if i == 0 { 12. } else { 10.5 }))
                    .text_color(if i == 0 {
                        theme::text()
                    } else {
                        theme::muted()
                    })
                    .child(line)
            }))
    }

    /// The corner a plot is made smaller or larger by, and the size it is being given.
    fn corner(
        &self,
        place: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let whole = (self.zoom - 1.).abs() < 0.001 && self.pan == Point::default();
        if self.picture.is_none() || self.is_empty() || !whole {
            return None;
        }
        let asked = self.drawn_size(window);
        let to = self.sizing.unwrap_or(asked);
        let scale = f32::from(place.size.width) / asked.width;
        let frame = Bounds::centered_at(
            place.center(),
            size(px(to.width * scale), px(to.height * scale)),
        );
        let dragged = self.sizing.is_some();
        // Nothing is drawn around a plot but while its size is being changed.
        let shown = dragged || self.at_corner;
        const GRIP: f32 = 28.;
        let grip = div()
            .id("plot-corner")
            .debug_selector(|| "plot-corner".into())
            .absolute()
            .left(frame.right() - px(GRIP / 2.))
            .top(frame.bottom() - px(GRIP / 2.))
            .size(px(GRIP))
            .flex()
            .items_center()
            .justify_center()
            .cursor(gpui::CursorStyle::ResizeUpLeftDownRight)
            .tooltip(tip("Drag to resize"))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                this.at_corner = *over;
                cx.notify();
            }))
            .when(shown, |d| {
                d.child(
                    div()
                        .size(px(8.))
                        .rounded(px(2.))
                        .border_1()
                        .border_color(theme::muted())
                        .bg(theme::surface()),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.finish_editing(cx);
                    this.hover = None;
                    this.sizing = Some(asked);
                    cx.notify();
                }),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .when(shown, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(frame.left())
                            .top(frame.top())
                            .w(frame.size.width)
                            .h(frame.size.height)
                            .border_1()
                            .border_color(theme::faint()),
                    )
                })
                .when(dragged, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(frame.left() + px(8.))
                            .top(frame.top() + px(8.))
                            .px(px(7.))
                            .py(px(3.))
                            .rounded(px(5.))
                            .bg(theme::ink())
                            .text_color(theme::on_ink())
                            .text_size(px(11.))
                            .child(format!("{} × {}", to.width, to.height)),
                    )
                })
                .child(grip)
                .into_any_element(),
        )
    }

    fn stage(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let idle = self.busy.is_none();
        let loaded = self.info.is_some();
        let place = self.place(window);
        let painted = self.painted.clone();
        // What the grid showed goes with the last of its plots.
        let drawn = !self.is_empty();
        // One in the colours from before would be a hole in the view until the new one is there.
        let in_colors = |p: &&Picture| p.dark == theme::dark_page();
        let picture = self.picture.as_ref().filter(|_| drawn).filter(in_colors);
        let image = picture.map(|p| (p.image.clone(), p.width));
        let detail = self
            .detail
            .as_ref()
            .filter(|_| picture.is_some())
            .map(|d| (d.image.clone(), d.part));
        let choosing =
            matches!(self.open, Some(Dropdown::AddPlot | Dropdown::ChangePlot)) || self.is_empty();
        let gallery = self
            .info
            .clone()
            .filter(|_| choosing && idle && !self.analysing);
        let gallery = gallery.map(|info| self.gallery(&info, cx));
        let blank = loaded && !self.can_show(self.view) && !self.is_empty();
        let switches = match loaded && idle && !blank && !self.is_empty() {
            true => self.switches(cx),
            false => Vec::new(),
        };
        let beside = 12. + switches.len() as f32 * (SWITCH + 2.);
        div()
            .id("stage")
            .debug_selector(|| "stage".into())
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .bg(if loaded {
                theme::page()
            } else {
                theme::paper()
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_stage_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &MouseDownEvent, _, cx| this.open_plot_menu(e.position, cx)),
            )
            .on_mouse_move(cx.listener(Self::on_stage_move))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if !over && this.hover.take().is_some() {
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    move |bounds, _, _| Bounds::new(bounds.origin + place.origin, place.size),
                    move |_, place, window, _| {
                        painted.set(place);
                        let Some((image, width)) = image else { return };
                        let _ = window.paint_image(place, px(0.).into(), image, 0, false);
                        if let Some((image, part)) = detail {
                            let zoom = place.size.width / width;
                            let place = Bounds::new(
                                place.origin + point(zoom * part.origin.x, zoom * part.origin.y),
                                size(zoom * part.size.width, zoom * part.size.height),
                            );
                            let _ = window.paint_image(place, px(0.).into(), image, 0, false);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .when(!loaded && idle, |d| {
                d.child(Self::message(vec![
                    "Open single-cell data to begin".into(),
                    "Drop a file on the window, or try a sample in the panel".into(),
                ]))
            })
            .when(blank && idle, |d| {
                d.child(Self::message(vec![
                    "There is nothing to draw of these cells yet".into(),
                    "Run the analysis to find clusters and a map of the cells".into(),
                ]))
            })
            .when(idle && self.drawing.is_none(), |d| {
                d.children(self.refused.clone().filter(|_| self.picture.is_none()).map(
                    |(_, why)| {
                        div()
                            .debug_selector(|| "refused".into())
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                trouble(why)
                                    .max_w(px(440.))
                                    .text_size(px(12.))
                                    .text_color(theme::text()),
                            )
                    },
                ))
            })
            .when(self.picking && self.can_pick(), |d| {
                d.cursor(gpui::CursorStyle::Crosshair)
            })
            .when(loaded && idle, |d| {
                d.children(self.loop_over(place))
                    .children(self.corner(place, window, cx))
                    .children(self.empty_cells(place, cx))
                    .children(self.outlines(place))
                    .child(
                        div()
                            .absolute()
                            .top(px(3.))
                            .right(px(8.))
                            .flex()
                            .gap(px(2.))
                            .children(switches),
                    )
                    .children(self.controls(window, cx))
                    .children(self.hover_card(window))
                    .children(self.picked_card(cx))
                    .children(gallery)
                    // Most plots are there before this is seen.
                    .when(self.drawing.is_some(), |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(24.))
                                .right(px(20.))
                                .text_size(px(10.))
                                .text_color(theme::faint())
                                .child("drawing…")
                                .with_animation(
                                    ("late", self.revision),
                                    Animation::new(Duration::from_millis(600)),
                                    |el, t| el.opacity(if t < 0.6 { 0. } else { 1. }),
                                ),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .top(px(7.))
                            .left(px(12.))
                            .right(px(beside))
                            .truncate()
                            .text_size(px(10.))
                            .text_color(theme::faint())
                            .child([self.says_hidden().unwrap_or_default(), match (self.view, &self.chosen) {
                                (View::Volcano, Some(chosen)) => format!(
                                    "right: higher in {} · left: higher in {} · p-values count every cell as a sample",
                                    clip(chosen, 20),
                                    clip(self.against.as_deref().unwrap_or("the rest"), 20),
                                ),
                                _ if self.is_empty() => String::new(),
                                (View::Conditions, _) => {
                                    let about = self.picture.as_ref().and_then(|p| p.about.clone());
                                    about.unwrap_or_default()
                                }
                                _ if self.picking && self.can_pick() => {
                                    "draw around cells to select them · Escape when done".into()
                                }
                                _ if self.seen_from().is_some() => {
                                    "drag to turn · scroll to zoom · double-click to reset".into()
                                }
                                _ if self.has_several() => "press a plot to change it · scroll to \
                                                            zoom · drag to move · double-click \
                                                            to reset"
                                    .into(),
                                _ => "point at a mark to read it · scroll to zoom · drag to move \
                                      · double-click to reset"
                                    .into(),
                            }].concat()),
                    )
            })
            .children(self.busy.as_ref().map(|b| self.working(b, cx)))
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.panel_width = side_width(window);
        self.keep_up(window, cx);
        self.keep_preview(window, cx);
        let mut focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        // With data the field is there only while the search is open. Keys pressed in one
        // that is not drawn would go nowhere, and a search left by its tab is over.
        if self.adding.as_ref().is_some_and(|a| !a.focused(window, cx)) {
            self.adding = None;
        }
        if self.info.is_some() && focused != self.listing {
            self.listing = false;
            if focused {
                window.focus(&self.focus);
                focused = false;
            }
        }
        let panel = self.has_panel().then(|| {
            let panel = self.panel(focused, cx).into_any_element();
            [panel, self.divider(cx).into_any_element()]
        });
        let sidebar = self
            .has_sidebar()
            .then(|| self.sidebar(cx).into_any_element());
        let stage = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(theme::on_page(|| {
                        let view = div().flex().flex_1().min_w_0().min_h_0();
                        let view = view.text_color(theme::text());
                        match self.page() {
                            Some(page) => view
                                .flex_col()
                                .child(self.behind(page, window, cx))
                                .children(self.bar_under(page, window, cx)),
                            None => view.child(self.stage(window, cx)),
                        }
                    }))
                    .children(sidebar),
            )
            .children(self.told(cx));
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::paper())
            .text_color(theme::text())
            .track_focus(&self.focus)
            // Before anything under the pointer hears of the press.
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.shut = None))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                if this.exporting.is_some() && this.focus.is_focused(window) {
                    match e.keystroke.key.as_str() {
                        "escape" => this.stop_exporting(window, cx),
                        "enter" => this.export_now(cx),
                        _ => {}
                    }
                    return;
                }
                if e.keystroke.key == "escape" && (this.picking || this.picked.is_some()) {
                    this.stop_picking(cx);
                }
                // Not while something is typed.
                if this.focus.is_focused(window) && !e.keystroke.modifiers.modified() {
                    match e.keystroke.key.as_str() {
                        "left" => this.turn_page(-1, cx),
                        "right" => this.turn_page(1, cx),
                        _ => {}
                    }
                }
            }))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .children(panel.into_iter().flatten())
                    .child(stage),
            )
            .children(
                self.adding_card(cx)
                    .map(|card| deferred(card).with_priority(3)),
            )
            .when(self.listing, |d| {
                d.child(deferred(self.search_card(cx)).with_priority(3))
            })
            .when(self.open == Some(Dropdown::Plot), |d| {
                let place = gpui::anchored()
                    .position(self.pressed_at)
                    .snap_to_window_with_margin(px(8.));
                let list = self.closing(self.plot_menu(cx), cx);
                d.child(deferred(place.child(list)).with_priority(2))
            })
            // Not deferred, as their own menus are.
            .children(self.subset_card(cx))
            .children(self.export_card(cx))
            .children(self.combining_card(cx))
            .children(self.public_card(cx))
    }
}

#[cfg(test)]
impl Viewer {
    pub fn fail(&mut self, why: &'static str, cx: &mut Context<Self>) {
        self.error = Some(why.into());
        cx.notify();
    }

    /// Changes the plot shown as the panel would.
    pub fn set_tune(&mut self, tune: Map<String, Value>, cx: &mut Context<Self>) {
        self.tunes.insert(self.view, tune);
        cx.notify();
    }

    /// Whether the plot has the colours of the view around it.
    pub fn is_in_colors(&self) -> bool {
        let picture = self.picture.as_ref();
        picture.is_none_or(|p| p.dark == theme::dark_page())
    }

    /// How large the plot is in the window.
    pub fn picture_size(&self) -> (f32, f32) {
        self.picture
            .as_ref()
            .map_or((0., 0.), |p| (p.width, p.height))
    }

    /// What the tests look at, in one line.
    pub fn seen(&self) -> Seen {
        Seen {
            doing: self.doing().map(Into::into),
            panel: self.chosen_panel(),
            cells: self.info.as_ref().map(|i| i.cells),
            view: self.view,
            by: self.by.clone(),
            grouping: self.grouping.clone(),
            genes: self.genes.clone(),
            groups: self.groups.iter().map(|g| g.name.clone()).collect(),
            passing: self.passing,
            leaving: self.leaving(),
            clusters: self.clusters_seen(),
            step: self.step_open().map(|s| format!("{s:?}")),
            page: self.page().map(behind::Page::key),
            unanswered: self.questions_open(),
            further: self.parts.contains(&Part::Trajectory) || self.parts.contains(&Part::Active),
            methods: self.methods_seen(),
            runs: self.compared_seen(),
            zoom: self.zoom,
            error: self
                .error
                .as_ref()
                .or(self.refused.as_ref().map(|r| &r.1))
                .map(|e| e.to_string()),
            picture: self.picture.as_ref().map(|p| p.key.clone()),
            hides: self.says_hidden(),
            hover: self.hover.as_ref().map(|h| h.0.clone()),
            code: self.busy.as_ref().map_or(&self.code, |b| &b.code).clone(),
            params: self.params.clone(),
            markers: self.markers.is_some(),
            menu: self.open.is_some(),
            listing: self.listing,
            additions: self.additions(),
            drawn: self.drawn.iter().cloned().collect(),
            hues: self.groups.iter().map(|g| g.color.clone()).collect(),
            lit: self.lit.clone(),
            inside: self.picked.as_ref().and_then(|p| p.told()),
            pages: self.pages.clone(),
            compared: (self.chosen.clone(), self.against.clone()),
            tune: json!(self.tunes.get(&self.view)),
            saved: self.saved.clone(),
            sharp: self.detail.as_ref().map(|d| d.scale),
            grid: self.grid.iter().map(grid::look_name).collect(),
            hits: self.hits.iter().map(|h| h.name().to_string()).collect(),
            scored: (
                self.info
                    .iter()
                    .flat_map(|i| &i.scores)
                    .map(|s| s.name.clone())
                    .collect(),
                self.scoring.error.as_ref().map(|e| e.to_string()),
            ),
            export: self.exporting.as_ref().map(|e| e.seen()),
            active: self.activity.seen(self.chosen.as_ref()),
            order: self.info.as_ref().and_then(|i| {
                let made = i.trajectory.as_ref()?;
                Some(made.groups.iter().map(|g| g.name.clone()).collect())
            }),
            subsets: self.subsets_seen(),
            side: self.info.as_ref().and_then(|i| {
                let shown = i.sides.iter().find(|s| s.shown)?;
                Some(shown.key.clone())
            }),
            told: self.telling_seen(),
            unsplit: self.splitting.error.as_ref().map(|e| e.to_string()),
        }
    }

    /// The small tab to turn to for the option that something in the panel is about, as
    /// `more-size`, unless it is there.
    pub fn shelf_of(&self, what: &str) -> Option<Shelf> {
        let of_view = self.options.as_ref().map(|(_, sections)| &**sections);
        let sections = match self.chosen_panel() {
            Some(i) => self.panel_options.get(i),
            None => of_view,
        };
        let about = |key: &str| format!("{what}-").contains(&format!("-{key}-"));
        let of = |s: &&Section| s.options.iter().any(|o| about(&o.key));
        let shelf = sections?.iter().find(of)?.shelf;
        (shelf != self.shelf).then_some(shelf)
    }

    /// Whether nothing more is on its way.
    pub fn settled(&self) -> bool {
        if self.page() == Some(behind::Page::Cells) {
            return self.cells_settled();
        }
        if self.page() == Some(behind::Page::Clusters) {
            return self.clusters_settled();
        }
        if self.page() == Some(behind::Page::Methods) {
            return self.methods_seen().is_some();
        }
        if self.page() == Some(behind::Page::Compare) {
            return self.busy.is_none() && self.compared_seen().is_some();
        }
        let done = self.picture.is_some() || self.refused.is_some() || !self.can_show(self.view);
        let still = self.drawing.is_none() && self.closing_in.is_none();
        self.busy.is_none() && still && !self.finding && done
    }
}

#[cfg(test)]
#[derive(Clone, Debug)]
pub struct Seen {
    /// What is being done.
    pub doing: Option<String>,
    /// The plot of the grid that is selected.
    pub panel: Option<usize>,
    pub cells: Option<usize>,
    pub view: View,
    pub by: Option<String>,
    pub grouping: Option<String>,
    pub genes: Vec<String>,
    pub groups: Vec<String>,
    pub passing: Option<usize>,
    /// How many cells the first step says would go.
    pub leaving: Option<usize>,
    /// How many clusters each map of that step has, and how firm those in use are.
    pub clusters: (Vec<usize>, Vec<f64>),
    /// What is written of the analysis, if it is about the data as they are.
    pub methods: Option<String>,
    /// How many cells changed cluster since the run before, and the settings that differ.
    pub runs: Option<(usize, Vec<String>)>,
    /// The questions these data cannot answer, and why.
    pub unanswered: Vec<(String, &'static str)>,
    /// Whether the settings of one of those are in the panel.
    pub further: bool,
    /// The step that is open, and the page read in the place of the plot.
    pub step: Option<String>,
    pub page: Option<&'static str>,
    pub zoom: f32,
    pub error: Option<String>,
    pub picture: Option<String>,
    /// What is said of the genes hidden in it.
    pub hides: Option<String>,
    pub hover: Option<Tip>,
    pub code: Option<String>,
    pub params: Params,
    pub markers: bool,
    pub menu: bool,
    pub listing: bool,
    /// What the bar lists that adds to a plot, while it is open.
    pub additions: Option<Vec<String>>,
    pub drawn: std::collections::BTreeSet<String>,
    pub hues: Vec<String>,
    pub lit: Option<String>,
    /// How many cells were drawn around.
    pub inside: Option<usize>,
    pub pages: Vec<String>,
    pub compared: (Option<String>, Option<String>),
    pub tune: Value,
    pub saved: Option<PathBuf>,
    /// The scale of the part in sight, where it is drawn by itself.
    pub sharp: Option<f32>,
    pub grid: Vec<String>,
    pub hits: Vec<String>,
    /// The scores there are, and what was wrong with the last one asked for.
    pub scored: (Vec<String>, Option<String>),
    /// The format and pixels chosen for export, and whether its picture is there.
    pub export: Option<(&'static str, (f64, f64), bool)>,
    /// How far looking for what is active is, and what was found in the group listed.
    pub active: (&'static str, Vec<String>),
    /// The groups in the order of the cells along a trajectory.
    pub order: Option<Vec<String>>,
    /// What can be added to the tooltip, and what was.
    pub told: (Vec<String>, Vec<String>),
    /// The subsets of the file, and the one shown.
    pub subsets: (Vec<String>, Option<String>),
    /// Which of X and .raw is shown, where there is a choice.
    pub side: Option<String>,
    /// Why a group was not split.
    pub unsplit: Option<String>,
}

/// The path a file is saved to: as typed, if its ending is one the save can write, or else
/// with that of `suggested` after it. The `.v2` of `plot.v2` is a part of the name.
fn with_ending(typed: &Path, suggested: &str) -> PathBuf {
    let kind = suggested.rsplit('.').next().unwrap_or("");
    let kinds: &[&str] = match kind {
        // Those of `ggsave`, which says itself that a .gif needs an animated plot.
        "png" | "jpg" | "tiff" | "svg" | "pdf" | "html" | "ggrs" => &[
            "png", "svg", "pdf", "jpg", "jpeg", "tif", "tiff", "html", "htm", "gif", "ggrs",
        ],
        "h5ad" | "cpx" => &["h5ad", "cpx"],
        _ => &[kind],
    };
    let ending = typed.extension().and_then(|e| e.to_str()).unwrap_or("");
    if kinds.iter().any(|k| k.eq_ignore_ascii_case(ending)) {
        return typed.to_path_buf();
    }
    let mut whole = typed.as_os_str().to_owned();
    whole.push(".");
    whole.push(kind);
    whole.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_ending_that_can_be_written_is_taken_for_one() {
        for (typed, suggested, path) in [
            ("/a/plot", "plot.png", "/a/plot.png"),
            ("/a.b/plot", "plot.png", "/a.b/plot.png"),
            ("/a/plot.v2", "plot.svg", "/a/plot.v2.svg"),
            ("/a/sample1.5", "plot.pdf", "/a/sample1.5.pdf"),
            ("/a/plot.PNG", "plot.png", "/a/plot.PNG"),
            ("/a/plot.pdf", "plot.png", "/a/plot.pdf"),
            ("/a/plot.h5ad", "plot.png", "/a/plot.h5ad.png"),
            ("/a/plot.v2", "plot.html", "/a/plot.v2.html"),
            ("/a/cells.cpx", "cellview.h5ad", "/a/cells.cpx"),
            // It would be a .cpx by another name, which cellview does not open again.
            ("/a/cells.zarr", "cellview.cpx", "/a/cells.zarr.cpx"),
            ("/a/markers.1", "markers.csv", "/a/markers.1.csv"),
            ("/a/again.py", "analysis.py", "/a/again.py"),
        ] {
            assert_eq!(with_ending(Path::new(typed), suggested), Path::new(path));
        }
    }

    #[test]
    fn a_magnified_plot_is_drawn_a_step_ahead() {
        assert_eq!(sharpness(1.), 1.);
        let mut zoom = 1.01;
        while zoom < CLOSEST {
            let ahead = sharpness(zoom) / zoom;
            assert!((1.41..=2.001).contains(&ahead), "{ahead} at {zoom}");
            zoom *= 1.03;
        }
    }
}
