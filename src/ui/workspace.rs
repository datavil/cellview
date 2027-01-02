//! The window: one dataset, and a row of tabs across the top, each a view of it.
//!
//! Whatever is done to the data in one tab, all have. A second dataset has a window of its
//! own.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    actions, div, prelude::*, px, relative, Animation, AnimationExt, App, Bounds, Context, Entity,
    ExternalPaths, FocusHandle, Focusable, Menu, MenuItem, MouseButton, OsAction, Pixels,
    SharedString, SystemMenuType, Window, WindowBounds,
};
use serde_json::{json, Value};

use crate::data::{View, KINDS};
use crate::settings::{self, Settings};
use crate::theme;
use crate::ui::dataset::{origin_name, shown_in, Dataset};
use crate::ui::parts::{clip, swallow, tip};
use crate::ui::viewer::grid::JUDGED_BY;
use crate::ui::viewer::{side_width, Viewer};

actions!(
    cellview,
    [
        OpenFile,
        NewTab,
        NewWindow,
        CloseTab,
        NextTab,
        PreviousTab,
        Tab1,
        Tab2,
        Tab3,
        Tab4,
        Tab5,
        Tab6,
        Tab7,
        Tab8,
        Tab9,
        Quit,
        HideApp,
        HideOthers,
        ShowAll,
        SavePlot,
        CopyPlot,
        SaveData,
        SaveMarkers,
        SaveScript,
        SaveNotebook,
        About,
        ReadGuide,
        ReportProblem,
        Downstream,
        Analyse,
        Find,
        AddToPlot,
        ResetView,
        ZoomIn,
        ZoomOut,
        ToggleDark,
        ToggleWhitePlots,
        TogglePanel,
        AdjustPlot,
        AddToGrid,
        SuggestTypes,
        ToggleFullScreen,
        Minimize,
        Zoom,
    ]
);

/// Shows a plot. One for all of them, so the menu has every plot the list has.
#[derive(Clone, Copy, PartialEq, gpui::Action)]
#[action(namespace = cellview, no_json)]
pub struct ShowPlot(pub View);

/// The bar at the top, which has the menus and the tabs. A tab's own part of the window begins
/// under it.
pub const TOP: f32 = 40.;
/// Where the guide is, and where problems are reported.
const HOME_PAGE: &str = "https://github.com/datavil/cellview";
/// Room at its left for a Mac's window buttons.
const LIGHTS: f32 = if cfg!(target_os = "macos") { 82. } else { 12. };

pub fn bind_keys(cx: &mut App) {
    use gpui::KeyBinding;
    cx.bind_keys([
        KeyBinding::new("secondary-o", OpenFile, None),
        KeyBinding::new("secondary-t", NewTab, None),
        KeyBinding::new("secondary-n", NewWindow, None),
        KeyBinding::new("secondary-w", CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        KeyBinding::new("secondary-}", NextTab, None),
        KeyBinding::new("secondary-{", PreviousTab, None),
        KeyBinding::new("secondary-1", Tab1, None),
        KeyBinding::new("secondary-2", Tab2, None),
        KeyBinding::new("secondary-3", Tab3, None),
        KeyBinding::new("secondary-4", Tab4, None),
        KeyBinding::new("secondary-5", Tab5, None),
        KeyBinding::new("secondary-6", Tab6, None),
        KeyBinding::new("secondary-7", Tab7, None),
        KeyBinding::new("secondary-8", Tab8, None),
        KeyBinding::new("secondary-9", Tab9, None),
        KeyBinding::new("secondary-q", Quit, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("alt-f4", Quit, None),
        KeyBinding::new("secondary-s", SavePlot, None),
        KeyBinding::new("secondary-shift-c", CopyPlot, None),
        KeyBinding::new("secondary-shift-s", SaveData, None),
        KeyBinding::new("secondary-r", Analyse, None),
        KeyBinding::new("secondary-f", Find, None),
        KeyBinding::new("secondary-l", AddToPlot, None),
        // On a Mac too, where the line above is ⌘F.
        KeyBinding::new("ctrl-f", Find, None),
        KeyBinding::new("secondary-0", ResetView, None),
        KeyBinding::new("secondary-=", ZoomIn, None),
        KeyBinding::new("secondary--", ZoomOut, None),
        KeyBinding::new("secondary-shift-d", ToggleDark, None),
        KeyBinding::new("secondary-shift-l", TogglePanel, None),
        KeyBinding::new("secondary-shift-a", AdjustPlot, None),
        KeyBinding::new("secondary-g", AddToGrid, None),
        KeyBinding::new("alt-secondary-0", ShowPlot(View::Grid), None),
        // The plain digits are the tabs, so the views take Alt with them.
        KeyBinding::new("alt-secondary-1", ShowPlot(View::Embedding), None),
        KeyBinding::new("alt-secondary-2", ShowPlot(View::Violin), None),
        KeyBinding::new("alt-secondary-3", ShowPlot(View::Dots), None),
        KeyBinding::new("alt-secondary-4", ShowPlot(View::Heatmap), None),
        KeyBinding::new("alt-secondary-5", ShowPlot(View::Matrix), None),
        KeyBinding::new("alt-secondary-6", ShowPlot(View::Stacked), None),
        KeyBinding::new("alt-secondary-7", ShowPlot(View::Volcano), None),
        KeyBinding::new("alt-secondary-8", ShowPlot(View::Markers), None),
        KeyBinding::new("alt-secondary-9", ShowPlot(View::Quality), None),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-h", HideApp, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
    ]);
    cx.on_action(|_: &Quit, cx: &mut App| cx.quit());
    cx.on_action(|_: &NewWindow, cx: &mut App| cx.defer(|cx| crate::open_window(None, false, cx)));
    cx.on_action(|_: &ReadGuide, cx: &mut App| cx.open_url(&format!("{HOME_PAGE}#readme")));
    cx.on_action(|_: &ReportProblem, cx: &mut App| cx.open_url(&format!("{HOME_PAGE}/issues/new")));
    cx.on_action(|_: &HideApp, cx: &mut App| cx.hide());
    cx.on_action(|_: &HideOthers, cx: &mut App| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx: &mut App| cx.unhide_other_apps());
}

/// The menu bar. Built again when the theme changes, so its item names the way it would
/// go.
pub fn menus() -> Vec<Menu> {
    use crate::ui::input;
    vec![
        Menu {
            name: "cellview".into(),
            items: vec![
                MenuItem::action("About cellview", About),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide cellview", HideApp),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit cellview", Quit),
            ],
        },
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("New Window", NewWindow),
                MenuItem::action("New Tab", NewTab),
                MenuItem::action("Open…", OpenFile),
                MenuItem::separator(),
                MenuItem::action("Export Plot…", SavePlot),
                MenuItem::action("Save Data…", SaveData),
                MenuItem::action("Save Marker Genes…", SaveMarkers),
                MenuItem::action("Save Python Script…", SaveScript),
                MenuItem::action("Save Jupyter Notebook…", SaveNotebook),
                MenuItem::separator(),
                MenuItem::action("Close Tab", CloseTab),
            ],
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
                MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
                MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Copy Plot", CopyPlot),
                MenuItem::separator(),
                MenuItem::action("Find a Gene", Find),
                MenuItem::action("Add to the Plot…", AddToPlot),
            ],
        },
        Menu {
            name: "Analysis".into(),
            items: vec![
                MenuItem::action("Run the Analysis", Analyse),
                MenuItem::separator(),
                MenuItem::action("Downstream Analysis", Downstream),
            ],
        },
        Menu {
            name: "Plot".into(),
            items: vec![MenuItem::action(
                View::Embedding.label(),
                ShowPlot(View::Embedding),
            )]
            .into_iter()
            .chain(KINDS.iter().map(|(title, views)| {
                MenuItem::submenu(Menu {
                    name: (*title).into(),
                    items: views
                        .iter()
                        .map(|v| MenuItem::action(v.label(), ShowPlot(*v)))
                        .collect(),
                })
            }))
            .collect(),
        },
        Menu {
            name: "View".into(),
            items: [
                MenuItem::action("Zoom In", ZoomIn),
                MenuItem::action("Zoom Out", ZoomOut),
                MenuItem::action("Reset the View", ResetView),
                MenuItem::separator(),
                MenuItem::action(
                    if theme::dark() {
                        "Light Mode"
                    } else {
                        "Dark Mode"
                    },
                    ToggleDark,
                ),
            ]
            .into_iter()
            // In a light window the plots are white anyway.
            .chain(theme::dark().then(|| {
                let says = match theme::white_plots() {
                    true => "Dark Plot Area",
                    false => "White Plot Area",
                };
                MenuItem::action(says, ToggleWhitePlots)
            }))
            .chain([
                MenuItem::action(
                    if theme::panel() {
                        "Hide the Left Panel"
                    } else {
                        "Show the Left Panel"
                    },
                    TogglePanel,
                ),
                MenuItem::action(
                    if theme::sidebar() {
                        "Hide the Plot's Settings"
                    } else {
                        "Adjust the Plot"
                    },
                    AdjustPlot,
                ),
                MenuItem::separator(),
                MenuItem::action("Enter Full Screen", ToggleFullScreen),
            ])
            .collect(),
        },
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
                MenuItem::separator(),
                MenuItem::action("Next Tab", NextTab),
                MenuItem::action("Previous Tab", PreviousTab),
            ],
        },
        Menu {
            name: "Help".into(),
            items: vec![
                MenuItem::action("cellview Guide", ReadGuide),
                MenuItem::action("Report a Problem…", ReportProblem),
            ],
        },
    ]
}

/// How long the window waits for the plot before it changes its colours without it.
const LONGEST_TURN: std::time::Duration = std::time::Duration::from_millis(400);

pub struct Workspace {
    /// What the window is about. Every tab shows this.
    set: Entity<Dataset>,
    /// Whether this window is the one that comes back at the next start.
    keeps: bool,
    /// The window's name, as the system was last told it.
    named: SharedString,
    /// The analysis: where the window starts, a part of it and not a tab to be closed.
    analysis: Entity<Viewer>,
    /// Whether that is in front, and not the one of `tabs` that is `active`.
    analysing: bool,
    /// What to bring back once the data are open, where nothing is kept of them alone.
    coming: Value,
    /// The data the tabs are arranged for: those of others are not written down as theirs.
    arranged: Option<u64>,
    /// Where the window is, and what writes that down once it is left alone.
    frame: Value,
    moving: Option<gpui::Task<()>>,
    /// What changes the colours at the latest, while the plot is drawn in the new ones.
    turning: Option<gpui::Task<()>>,
    /// The tabs for plots. There are none without data.
    tabs: Vec<Entity<Viewer>>,
    active: usize,
    focus: FocusHandle,
    /// Where the tabs are in the bar, where they do not all fit.
    along: gpui::ScrollHandle,
    /// The tabs as last written down, so they are written only when they change.
    saved: Value,
}

/// A tab being dragged along the bar, by where it was.
#[derive(Clone, Copy)]
struct DraggedTab(usize);

/// What follows the pointer while a tab is dragged: its name on a card.
struct TabGhost(SharedString);

impl Render for TabGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(6.))
            .rounded(px(7.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_md()
            .text_size(px(11.5))
            .text_color(theme::ink())
            .child(self.0.clone())
    }
}

impl Workspace {
    pub fn new(keeps: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let set = cx.new(Dataset::new);
        shown_in(window.window_handle(), &set, cx);
        let this = Workspace {
            analysis: Self::for_analysis(&set, window, cx),
            analysing: true,
            coming: Value::Null,
            arranged: None,
            frame: frame(window, cx),
            moving: None,
            turning: None,
            set,
            keeps,
            named: "cellview".into(),
            tabs: Vec::new(),
            active: 0,
            focus: cx.focus_handle(),
            along: Default::default(),
            saved: Value::Null,
        };
        // Another window has them already.
        if !cx.has_global::<Settings>() {
            let settings = Settings::load();
            theme::set_dark(settings.dark);
            theme::set_white_plots(settings.white_plots);
            theme::set_panel(settings.panel);
            theme::set_sidebar(settings.sidebar);
            theme::set_side_width(settings.side_width);
            cx.set_global(settings);
        }
        cx.set_menus(menus());
        cx.observe_window_bounds(window, |this, window, cx| {
            this.frame = frame(window, cx);
            this.moving = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(300))
                    .await;
                let _ = this.update(cx, |this, cx| this.save(cx));
            }));
        })
        .detach();
        // Light or dark is of all windows.
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        this.focus_front(window, cx);
        this
    }

    /// The tab for the analysis of the data.
    fn for_analysis(
        set: &Entity<Dataset>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Viewer> {
        let tab = cx.new(|cx| {
            let mut tab = Viewer::new(set.clone(), window, cx);
            tab.analysing = true;
            tab
        });
        cx.observe_in(&tab, window, |this, tab, window, cx| {
            if tab.update(cx, |tab, _| std::mem::take(&mut tab.opened)) {
                this.arrange_for_data(window, cx);
            }
            this.save(cx);
            cx.notify();
        })
        .detach();
        tab
    }

    /// Brings the analysis forward. Without data it is where a file is asked for.
    pub fn analyse_in_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.analysing = true;
        self.save(cx);
        self.focus_front(window, cx);
    }

    fn focus_front(&self, window: &mut Window, cx: &mut Context<Self>) {
        // The analysis is the first in the bar.
        let at = if self.analysing { 0 } else { self.active + 1 };
        self.along.scroll_to_item(at);
        self.active().update(cx, |tab, cx| {
            if tab.is_blank() {
                tab.focus_input(window, cx)
            } else {
                window.focus(&tab.focus_handle(cx))
            }
        });
        cx.notify();
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let (dark, white_plots) = theme::coming();
        self.turn_to(!dark, white_plots, cx);
    }

    fn toggle_white_plots(&mut self, cx: &mut Context<Self>) {
        let (dark, white_plots) = theme::coming();
        self.turn_to(dark, !white_plots, cx);
    }

    /// Changes the colours once the plot in front is drawn in them, or it would lag behind the
    /// window. One that takes long is not waited for.
    fn turn_to(&mut self, dark: bool, white_plots: bool, cx: &mut Context<Self>) {
        theme::turn_to(dark, white_plots);
        self.turning = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LONGEST_TURN).await;
            let _ = this.update(cx, |this, cx| this.turn(cx));
        }));
        self.active().update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn turn(&mut self, cx: &mut Context<Self>) {
        self.turning = None;
        theme::turn();
        self.redrawn(cx);
    }

    /// Put away the panel at the left, or bring it back.
    fn toggle_panel(&mut self, cx: &mut Context<Self>) {
        theme::set_panel(!theme::panel());
        self.redrawn(cx);
    }

    /// Put away the panel that adjusts the plot, or bring it back.
    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        theme::set_sidebar(!theme::sidebar());
        self.redrawn(cx);
    }

    fn redrawn(&mut self, cx: &mut Context<Self>) {
        settings::change(cx, |_| {});
        cx.set_menus(menus());
        for tab in self.tabs.iter().chain([&self.analysis]) {
            tab.update(cx, |tab, cx| {
                tab.reset_zoom();
                cx.notify();
            });
        }
        cx.notify();
    }

    /// The panel at the left, there or not, as a little window with that side filled in.
    fn panel_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = theme::panel();
        div()
            .id("panel-toggle")
            .debug_selector(|| "panel-toggle".into())
            .group("panel-toggle")
            .flex_none()
            .mb(px(6.))
            .px(px(7.))
            .py(px(6.))
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::border()))
            .on_mouse_down(MouseButton::Left, swallow)
            .tooltip(tip(format!(
                "{} the left panel  {}",
                if shown { "Hide" } else { "Show" },
                theme::keys("⇧⌘L")
            )))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(cx)))
            .child(
                div()
                    .w(px(14.))
                    .h(px(11.))
                    .flex()
                    .rounded(px(2.))
                    .border_1()
                    .border_color(theme::faint())
                    .group_hover("panel-toggle", |s| s.border_color(theme::ink()))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .h_full()
                            .w(px(if shown { 5. } else { 1. }))
                            .bg(theme::faint())
                            .group_hover("panel-toggle", |s| s.bg(theme::ink())),
                    ),
            )
    }

    /// The panel at the right, there or not, as a little window with that side filled in.
    fn sidebar_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = theme::sidebar();
        div()
            .id("sidebar-toggle")
            .debug_selector(|| "sidebar-toggle".into())
            .group("sidebar-toggle")
            .flex_none()
            .mb(px(6.))
            .px(px(7.))
            .py(px(6.))
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::border()))
            .on_mouse_down(MouseButton::Left, swallow)
            .tooltip(tip(format!(
                "{} the plot settings  {}",
                if shown { "Hide" } else { "Show" },
                theme::keys("⇧⌘A")
            )))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)))
            .child(
                div()
                    .w(px(14.))
                    .h(px(11.))
                    .flex()
                    .justify_end()
                    .rounded(px(2.))
                    .border_1()
                    .border_color(theme::faint())
                    .group_hover("sidebar-toggle", |s| s.border_color(theme::ink()))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .h_full()
                            .w(px(if shown { 5. } else { 1. }))
                            .bg(theme::faint())
                            .group_hover("sidebar-toggle", |s| s.bg(theme::ink())),
                    ),
            )
    }

    /// Keeps the plots white in a dark window: a little window with its page filled in.
    fn white_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let white = theme::white_plots();
        div()
            .id("white-plots")
            .debug_selector(|| "white-plots".into())
            .group("white-plots")
            .flex_none()
            .mb(px(6.))
            .px(px(7.))
            .py(px(6.))
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::border()))
            .on_mouse_down(MouseButton::Left, swallow)
            .tooltip(tip(if white {
                "Dark plot area"
            } else {
                "White plot area"
            }))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_white_plots(cx)))
            .child(
                div()
                    .w(px(14.))
                    .h(px(11.))
                    .p(px(2.))
                    .rounded(px(2.))
                    .border_1()
                    .border_color(theme::faint())
                    .group_hover("white-plots", |s| s.border_color(theme::ink()))
                    .when(white, |d| {
                        d.child(div().size_full().rounded(px(1.)).bg(theme::ink()))
                    }),
            )
    }

    fn theme_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = theme::dark();
        div()
            .id("theme")
            .debug_selector(|| "theme".into())
            .flex_none()
            .mb(px(6.))
            .px(px(7.))
            .py(px(3.))
            .rounded(px(5.))
            .text_size(px(11.))
            .text_color(theme::faint())
            .cursor_pointer()
            .hover(|s| s.bg(theme::border()).text_color(theme::ink()))
            .on_mouse_down(MouseButton::Left, swallow)
            .tooltip(tip(if dark { "Light mode" } else { "Dark mode" }))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx)))
            .child(if dark { "☀" } else { "☾" })
    }

    /// Open a new tab of the same data beside the one in front, and bring it forward.
    pub fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Viewer> {
        let set = self.set.clone();
        let tab = cx.new(|cx| Viewer::new(set, window, cx));
        // The tab's name and activity show in the bar, which is drawn here, and what it
        // has open goes into the session.
        cx.observe_in(&tab, window, |this, tab, window, cx| {
            if let Some(name) = tab.update(cx, |tab, _| tab.to_map.take()) {
                this.map_beside(&tab, name, window, cx);
            }
            this.save(cx);
            cx.notify();
        })
        .detach();
        let at = if self.tabs.is_empty() {
            0
        } else {
            self.active + 1
        };
        self.tabs.insert(at, tab.clone());
        self.active = at;
        self.analysing = false;
        self.focus_front(window, cx);
        tab
    }

    /// Another way to look at the data, which starts from the way in front.
    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let front = self.active();
        if !front.read(cx).is_ready() {
            return;
        }
        let tab = self.add(window, cx);
        front.update(cx, |front, cx| {
            tab.update(cx, |tab, cx| {
                tab.like(front, cx);
                tab.clear(cx)
            })
        });
    }

    /// Shows a gene or column on a map in another tab, so that the plot it was pressed in stays.
    /// The tab opened for the one before is used again while it shows a map.
    fn map_beside(
        &mut self,
        from: &Entity<Viewer>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // What takes long can come when another tab is looked at.
        if self.active() != *from {
            return;
        }
        let map = from.read(cx).map.as_ref().and_then(|t| t.upgrade());
        let map = map.filter(|t| t.read(cx).is_map());
        match map.and_then(|t| self.tabs.iter().position(|o| *o == t)) {
            Some(i) => self.activate(i, window, cx),
            None => {
                self.new_tab(window, cx);
                let map = self.active().downgrade();
                from.update(cx, |from, _| from.map = Some(map));
            }
        }
        self.active().update(cx, |tab, cx| tab.map_of(name, cx));
    }

    /// Move a tab to another place in the bar, keeping the one in front.
    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let front = self.tabs[self.active].clone();
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self.tabs.iter().position(|t| *t == front).unwrap_or(0);
        self.save(cx);
        cx.notify();
    }

    /// Writes down what is open: for the next start, and for when these data are opened again.
    fn save(&mut self, cx: &App) {
        let tabs: Vec<Value> = self.tabs.iter().map(|t| t.read(cx).session()).collect();
        let known = self.set.read(cx).known();
        let now = json!({
            "open": known.origin,
            "tabs": tabs,
            "active": self.active,
            "analysis": self.analysis.read(cx).session(),
            "analysing": self.analysing,
            "params": known.info.as_ref().map(|_| &known.params),
            "hidden": *known.hidden,
            "window": self.frame,
        });
        if now == self.saved {
            return;
        }
        if self.keeps {
            settings::write("session.json", &now);
        }
        if let Some(origin) = &known.origin {
            if self.arranged == Some(known.data) && known.info.is_some() {
                settings::write_look(origin, &now);
            }
        }
        self.saved = now;
    }

    /// Reopen the data and the tabs of the last session.
    pub fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = settings::read::<Value>("session.json") {
            self.bring_back(&session, window, cx);
        }
    }

    fn bring_back(&mut self, session: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some((origin, tabs, active)) = last_session(session) else {
            return;
        };
        let mut look = session.clone();
        look["open"] = json!(origin);
        look["tabs"] = json!(tabs);
        look["active"] = json!(active);
        self.arrange(&look, window, cx);
        self.coming = look;
        self.active().update(cx, |tab, cx| tab.reopen(&origin, cx));
    }

    /// Puts the tabs as they were.
    fn arrange(&mut self, look: &Value, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.clear();
        self.active = 0;
        for entry in look["tabs"].as_array().into_iter().flatten() {
            let tab = self.add(window, cx);
            tab.update(cx, |tab, cx| tab.restore(entry, cx));
        }
        self.analysis
            .update(cx, |tab, cx| tab.restore(&look["analysis"], cx));
        if look["analysing"] == false && !self.tabs.is_empty() {
            let front = look["active"].as_u64().unwrap_or(0) as usize;
            self.activate(front.min(self.tabs.len() - 1), window, cx);
        } else {
            self.analyse_in_front(window, cx);
        }
    }

    /// Data were opened: brings back the tabs and settings they had, or starts at the analysis.
    fn arrange_for_data(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (origin, data) = {
            let known = self.set.read(cx).known();
            (known.origin.clone().unwrap_or_default(), known.data)
        };
        let coming = Some(std::mem::take(&mut self.coming)).filter(|l| l["open"] == *origin);
        // At the start the tabs are there before the data: they stay, and take in what they
        // could not without them.
        let there = coming.as_ref().is_some_and(|look| {
            let tabs = look["tabs"].as_array().map_or(0, Vec::len);
            tabs == self.tabs.len()
        });
        match coming.or_else(|| settings::read_look(&origin)) {
            Some(look) => {
                if there {
                    for (tab, entry) in self
                        .tabs
                        .iter()
                        .zip(look["tabs"].as_array().into_iter().flatten())
                    {
                        tab.update(cx, |tab, cx| tab.restore(entry, cx));
                    }
                } else {
                    self.arrange(&look, window, cx);
                }
                // Those of the last analysis are there already. These may have been changed since.
                if let Ok(params) = serde_json::from_value(look["params"].clone()) {
                    self.set.update(cx, |set, cx| set.set_params(params, cx));
                }
                if let Ok(hidden) = serde_json::from_value::<Vec<String>>(look["hidden"].clone()) {
                    self.set.update(cx, |set, cx| set.hide(&hidden, true, cx));
                }
            }
            None => {
                if self.tabs.is_empty() {
                    self.add(window, cx);
                }
                // What was wanted of the file before is not of this one.
                self.analysis.update(cx, |tab, _| tab.reprocessing = false);
                self.analyse_in_front(window, cx);
            }
        }
        self.arranged = Some(data);
        self.saved = Value::Null;
    }

    /// The tab in front.
    pub fn active(&self) -> Entity<Viewer> {
        if self.analysing {
            return self.analysis.clone();
        }
        self.tabs[self.active].clone()
    }

    pub fn activate(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        self.active = i;
        self.analysing = false;
        self.save(cx);
        self.focus_front(window, cx);
    }

    /// Close a tab. The analysis is left when the last is gone.
    fn close(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        self.tabs.remove(i);
        if self.active > i || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        if self.analysing || self.tabs.is_empty() {
            return self.analyse_in_front(window, cx);
        }
        self.activate(self.active, window, cx);
    }

    /// Close what is in front: a tab, or the data where only the analysis of them is left.
    fn close_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.analysing {
            return self.close(self.active, window, cx);
        }
        if self.tabs.is_empty() {
            self.set = cx.new(Dataset::new);
            shown_in(window.window_handle(), &self.set, cx);
            self.analysis = Self::for_analysis(&self.set.clone(), window, cx);
            self.analyse_in_front(window, cx);
        }
    }

    /// Whether nothing was opened in this window yet.
    pub fn is_free(&self, cx: &App) -> bool {
        self.set.read(cx).known().origin.is_none()
    }

    /// Open files: the first in this window, in place of what it has, and each other in a
    /// window of its own.
    pub fn open_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some(path) = paths.into_iter().next() {
            self.active().update(cx, |tab, cx| tab.open_path(path, cx));
        }
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.tabs.len() as isize + 1;
        let now = if self.analysing { 0 } else { self.active + 1 };
        let next = (now as isize + by).rem_euclid(n) as usize;
        self.go_to(next + 1, window, cx);
    }

    /// ⌘1 goes to the analysis, ⌘2 to ⌘8 to the tabs after it, and ⌘9 to the last.
    fn go_to(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        match n {
            1 => self.analyse_in_front(window, cx),
            n => self.activate(n - 2, window, cx),
        }
    }

    /// Shows a plot in the tab in front, or in a new one where it would take the place of
    /// the analysis or of several plots.
    fn show(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        let front = self.active();
        if view == View::Grid {
            return front.update(cx, |tab, cx| tab.add_a_plot(cx));
        }
        let taken = if self.analysing {
            !JUDGED_BY.contains(&view)
        } else {
            front.read(cx).has_several()
        };
        if taken {
            self.new_tab(window, cx);
        }
        self.active().update(cx, |tab, cx| tab.show(view, cx));
    }
}

/// Where a window is, as it is written down. In full screen that is where it was before.
fn frame(window: &Window, cx: &App) -> Value {
    let bounds = window.window_bounds();
    let full = matches!(bounds, WindowBounds::Fullscreen(_));
    let bounds = bounds.get_bounds();
    json!({
        "x": f32::from(bounds.origin.x),
        "y": f32::from(bounds.origin.y),
        "width": f32::from(bounds.size.width),
        "height": f32::from(bounds.size.height),
        "full": full,
        "screen": window.display(cx).and_then(|d| d.uuid().ok()).map(|id| id.to_string()),
    })
}

/// Where the window was at the end of the last session, and on which screen. None where that
/// screen is gone, or has no room for it there any more.
pub fn last_frame(cx: &App) -> Option<(WindowBounds, gpui::DisplayId)> {
    let session: Value = settings::read("session.json")?;
    let kept = &session["window"];
    let screen = cx.displays().into_iter().find(|d| {
        d.uuid()
            .is_ok_and(|id| kept["screen"] == id.to_string().as_str())
    })?;
    let bounds = frame_within(kept, screen.bounds().size)?;
    let bounds = if kept["full"] == true {
        WindowBounds::Fullscreen(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    Some((bounds, screen.id()))
}

/// The bounds that were written down, if a screen this large holds the title bar.
fn frame_within(kept: &Value, room: gpui::Size<Pixels>) -> Option<Bounds<Pixels>> {
    let side = |key: &str| kept[key].as_f64().map(|v| px(v as f32));
    let bounds = Bounds::new(
        gpui::point(side("x")?, side("y")?),
        gpui::size(side("width")?, side("height")?),
    );
    let held = bounds.origin.x > -bounds.size.width / 2.
        && bounds.center().x < room.width
        && bounds.origin.y >= px(0.)
        && bounds.origin.y + px(TOP) < room.height
        && bounds.size.width >= px(100.)
        && bounds.size.height >= px(100.);
    held.then_some(bounds)
}

/// What was open, the tabs, and the one in front. In the first version each tab had a file of
/// its own: of those, the file in front comes back with the tabs that showed it.
fn last_session(session: &Value) -> Option<(String, Vec<Value>, usize)> {
    let tabs = session["tabs"].as_array()?;
    let front = session["active"].as_u64().unwrap_or(0) as usize;
    if let Some(origin) = session["open"].as_str() {
        let front = front.min(tabs.len().saturating_sub(1));
        return Some((origin.into(), tabs.clone(), front));
    }
    let front = front.min(tabs.len().checked_sub(1)?);
    let origin = tabs[front]["open"].as_str()?;
    let same = |tab: &&Value| tab["open"] == origin;
    let before = tabs[..front].iter().filter(same).count();
    let tabs = tabs.iter().filter(same).cloned().collect();
    Some((origin.into(), tabs, before))
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

impl Workspace {
    /// The one bar of the window: the menus at the left, over the panel, then the analysis and the
    /// tabs, and what changes the window at the right.
    fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The system's buttons are not there in full screen, nor is the room for them.
        let left = if window.is_fullscreen() { 12. } else { LIGHTS };
        let front = self.active();
        let panel = front.read(cx).has_panel();
        let menus = front.update(cx, |tab, cx| tab.toolbar(cx).into_any_element());
        let side = if panel { side_width(window) } else { 0. };
        // What is open is said here only while the panel, which says it too, is hidden.
        let roomy = !panel && f32::from(window.viewport_size().width) > 640.;
        let origin = self.set.read(cx).known().origin.as_ref();
        let name = origin.filter(|_| roomy).map(|o| clip(&origin_name(o), 28));
        div()
            .id("title-bar")
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .h(px(TOP))
            .pr(px(12.))
            .bg(theme::bar())
            // Dragging it moves the window.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            // The hairline is drawn first, under the tabs, so the tab in front covers it
            // and runs into its plot beneath.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(1.))
                    .bg(theme::border()),
            )
            // The analysis and the tabs after it begin where the plots do, beside the panel.
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h_full()
                    .items_end()
                    .min_w(px(side))
                    .pl(px(left))
                    .child(self.panel_button(cx))
                    .child(menus),
            )
            .child(
                div()
                    .id("tabs")
                    .flex()
                    .min_w_0()
                    .h_full()
                    .items_end()
                    .gap(px(2.))
                    .overflow_x_scroll()
                    .track_scroll(&self.along)
                    .child(self.analysis_button(cx))
                    .children(
                        self.tabs
                            .iter()
                            .enumerate()
                            .map(|(i, tab)| self.tab(i, tab, cx).into_any_element()),
                    ),
            )
            .when(!self.analysis.read(cx).is_blank(), |d| {
                d.child(self.add_button(cx))
            })
            .child(
                div()
                    .debug_selector(|| "window-drag".into())
                    .flex_1()
                    // Always enough to take the window by.
                    .min_w(px(32.))
                    .h_full()
                    .window_control_area(gpui::WindowControlArea::Drag)
                    .when(cfg!(windows), |d| d.occlude()),
            )
            .children(name.map(|name| {
                div()
                    .flex_none()
                    .mb(px(9.))
                    .mr(px(8.))
                    .font_family(theme::MONO)
                    .text_size(px(10.))
                    .text_color(theme::faint())
                    .child(name)
            }))
            // The first of them, so that the others stay where they are as it comes and goes.
            .when(theme::dark(), |d| d.child(self.white_button(cx)))
            .child(self.sidebar_button(cx))
            .child(self.theme_button(cx))
            // On a Mac it is in About cellview, in the menu bar.
            .when(cfg!(not(target_os = "macos")), |d| {
                d.child(
                    div()
                        .flex_none()
                        .mb(px(6.))
                        .px(px(7.))
                        .py(px(3.))
                        .text_size(px(10.5))
                        .text_color(theme::faint())
                        .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                )
                .children(window_buttons(window))
            })
    }

    /// The analysis, which is a tab like the others but stays where it is and has no ×. It always
    /// has its name, as it is the one people look for.
    fn analysis_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let front = self.analysing;
        let analysis = self.analysis.read(cx);
        let activity = analysis.activity();
        let says = (analysis.doing()).unwrap_or("Steps of the analysis".into());
        let color = if front { theme::ink() } else { theme::muted() };
        tab_shape(front)
            .id("analysis")
            .debug_selector(|| "analysis".into())
            .px(px(12.))
            .tooltip(tip(says))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.analyse_in_front(window, cx);
                }),
            )
            .child(crate::icons::icon("analysis", 15., color))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(color)
                    .child("Analysis"),
            )
            .when_some(activity, |d, fraction| {
                d.child(spinner(usize::MAX, fraction))
            })
    }

    fn tab(&self, i: usize, tab: &Entity<Viewer>, cx: &mut Context<Self>) -> impl IntoElement {
        let viewer = tab.read(cx);
        let title = viewer.title(cx);
        let (activity, doing) = (viewer.activity(), viewer.doing());
        let front = i == self.active && !self.analysing;
        let group: SharedString = format!("tab-{i}").into();

        tab_shape(front)
            .id(("tab", i))
            .debug_selector(move || format!("tab-{i}"))
            .group(group.clone())
            .max_w(px(300.))
            .when(front, |d| d.pl(px(12.)).pr(px(6.)))
            // As wide as its name when open, and a small picture of the plot when not.
            .when(!front, |d| d.px(px(10.)))
            .when(!front || doing.is_some(), |d| {
                d.tooltip(tip(doing.unwrap_or(title.clone())))
            })
            // Dragged along the bar to reorder; dropped on another tab, it
            // takes that tab's place.
            .on_drag(DraggedTab(i), {
                let title = title.clone();
                move |_, _, _, cx| cx.new(|_| TabGhost(title.clone()))
            })
            .drag_over::<DraggedTab>(|style, _, _, _| style.bg(theme::border()))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                this.move_tab(dragged.0, i, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.activate(i, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close(i, window, cx);
                }),
            )
            .when(front || activity.is_none(), |d| {
                let color = if front { theme::ink() } else { theme::muted() };
                d.child(crate::icons::icon(viewer.icon(), 15., color))
            })
            .when(front, |d| {
                d.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.5))
                        .text_color(theme::ink())
                        .child(title.clone()),
                )
            })
            .when_some(activity, |d, fraction| d.child(spinner(i, fraction)))
            .when(front, |d| {
                d.child(
                    div()
                        .id(("close-tab", i))
                        .debug_selector(move || format!("close-tab-{i}"))
                        .flex_none()
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .text_size(px(13.))
                        .text_color(theme::faint())
                        .hover(|s| s.bg(theme::sunken()).text_color(theme::ink()))
                        .child("×")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .tooltip(tip(format!("Close tab  {}", theme::keys("⌘W"))))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.close(i, window, cx)),
                        ),
                )
            })
    }

    fn add_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("new-tab")
            .debug_selector(|| "new-tab".into())
            .flex_none()
            .mb(px(4.))
            .ml(px(4.))
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .text_size(px(16.))
            .text_color(theme::muted())
            .cursor_pointer()
            .hover(|s| s.bg(theme::border()).text_color(theme::ink()))
            .tooltip(tip(format!("New tab  {}", theme::keys("⌘T"))))
            .on_mouse_down(MouseButton::Left, swallow)
            .on_click(cx.listener(|this, _, window, cx| this.new_tab(window, cx)))
            .child("+")
    }
}

/// What every tab in the bar looks like, in front of the others or behind.
fn tab_shape(front: bool) -> gpui::Div {
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(6.))
        .flex_none()
        .h(px(31.))
        .rounded_t(px(8.))
        .cursor_pointer()
        .when(front, |d| {
            d.bg(theme::surface())
                .border_1()
                .border_b_0()
                .border_color(theme::border())
        })
        .when(!front, |d| {
            d.bg(theme::tab_behind()).hover(|s| s.bg(theme::paper()))
        })
}

/// Minimise, maximise and close, where the system does not draw them: always
/// on Windows, whose title bar ours replaces, and on Linux when the
/// compositor leaves the frame to the app.
fn window_buttons(window: &Window) -> Option<impl IntoElement> {
    let drawn_here = cfg!(windows)
        || (cfg!(target_os = "linux")
            && matches!(
                window.window_decorations(),
                gpui::Decorations::Client { .. }
            ));
    if !drawn_here {
        return None;
    }
    use gpui::WindowControlArea as Area;
    let button = |id: &'static str, glyph: &'static str, area: Area| {
        div()
            .id(id)
            .w(px(40.))
            .h(px(TOP))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.))
            .text_color(theme::muted())
            .window_control_area(area)
            .when(area == Area::Close, |d| {
                d.hover(|s| s.bg(theme::danger()).text_color(theme::on_ink()))
            })
            .when(area != Area::Close, |d| {
                d.hover(|s| s.bg(theme::border()).text_color(theme::ink()))
            })
            .debug_selector(move || id.into())
            // Windows acts on these areas itself, but only on a press nothing
            // here has taken, and the workspace behind takes one for focus.
            .when(cfg!(windows), |d| d.occlude())
            // Linux needs telling.
            .when(cfg!(target_os = "linux"), |d| {
                d.on_mouse_down(MouseButton::Left, swallow)
                    .on_click(move |_, window, _| match area {
                        Area::Min => window.minimize_window(),
                        Area::Max => window.zoom_window(),
                        _ => window.remove_window(),
                    })
            })
            .child(glyph)
    };
    let maximized = window.is_maximized();
    Some(
        div()
            .flex()
            .flex_none()
            .ml(px(6.))
            .mr(px(-12.))
            .child(button("window-min", "─", Area::Min))
            .child(button(
                "window-max",
                if maximized { "❐" } else { "□" },
                Area::Max,
            ))
            .child(button("window-close", "✕", Area::Close)),
    )
}

/// Which edge of the window a press at `p` is on, for a window that draws
/// its own frame.
fn resize_edge(
    p: gpui::Point<gpui::Pixels>,
    size: gpui::Size<gpui::Pixels>,
) -> Option<gpui::ResizeEdge> {
    use gpui::ResizeEdge as E;
    const GRIP: f32 = 6.0;
    let (x, y) = (f32::from(p.x), f32::from(p.y));
    let (w, h) = (f32::from(size.width), f32::from(size.height));
    let (left, right, top, bottom) = (x < GRIP, x > w - GRIP, y < GRIP, y > h - GRIP);
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => E::TopLeft,
        (_, true, true, _) => E::TopRight,
        (true, _, _, true) => E::BottomLeft,
        (_, true, _, true) => E::BottomRight,
        (true, ..) => E::Left,
        (_, true, ..) => E::Right,
        (_, _, true, _) => E::Top,
        (.., true) => E::Bottom,
        _ => return None,
    })
}

/// A job's progress on its tab: a bar filling where the job knows how far it
/// is, and a dot that breathes where it does not.
fn spinner(i: usize, fraction: Option<f32>) -> gpui::AnyElement {
    match fraction {
        Some(f) => div()
            .flex_none()
            .w(px(22.))
            .h(px(3.))
            .rounded_full()
            .bg(theme::border())
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative(f.clamp(0.05, 1.0)))
                    .bg(theme::ink()),
            )
            .into_any_element(),
        None => div()
            .id(("tab-busy", i))
            .flex_none()
            .size(px(6.))
            .rounded_full()
            .bg(theme::ink())
            .with_animation(
                ("breathe", i),
                Animation::new(Duration::from_millis(1100)).repeat(),
                |el, t| el.opacity(0.25 + 0.75 * (t * std::f32::consts::PI).sin()),
            )
            .into_any_element(),
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Before anything takes its colours, so that all of the window has the same.
        if self.turning.is_some() && self.active().read(cx).is_ready_to_turn() {
            self.turn(cx);
        }
        let origin = self.set.read(cx).known().origin.clone();
        let name: SharedString = origin.map_or("cellview".into(), |o| origin_name(&o).into());
        if name != self.named {
            window.set_window_title(&name);
            self.named = name;
        }
        let client_side = matches!(
            window.window_decorations(),
            gpui::Decorations::Client { .. }
        );
        div()
            .flex()
            .flex_col()
            .size_full()
            .font_family(theme::SANS)
            .bg(theme::paper())
            .text_color(theme::text())
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &OpenFile, window, cx| {
                this.active()
                    .update(cx, |tab, cx| tab.prompt_open(false, window, cx))
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close_front(window, cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.step(1, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, window, cx| this.step(-1, window, cx)))
            .on_action(cx.listener(|this, _: &Tab1, window, cx| this.go_to(1, window, cx)))
            .on_action(cx.listener(|this, _: &Tab2, window, cx| this.go_to(2, window, cx)))
            .on_action(cx.listener(|this, _: &Tab3, window, cx| this.go_to(3, window, cx)))
            .on_action(cx.listener(|this, _: &Tab4, window, cx| this.go_to(4, window, cx)))
            .on_action(cx.listener(|this, _: &Tab5, window, cx| this.go_to(5, window, cx)))
            .on_action(cx.listener(|this, _: &Tab6, window, cx| this.go_to(6, window, cx)))
            .on_action(cx.listener(|this, _: &Tab7, window, cx| this.go_to(7, window, cx)))
            .on_action(cx.listener(|this, _: &Tab8, window, cx| this.go_to(8, window, cx)))
            .on_action(
                cx.listener(|this, _: &Tab9, window, cx| {
                    this.go_to(this.tabs.len() + 1, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Find, window, cx| {
                this.active()
                    .update(cx, |tab, cx| tab.focus_input(window, cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleDark, _, cx| this.toggle_theme(cx)))
            .on_action(cx.listener(|this, _: &ToggleWhitePlots, _, cx| this.toggle_white_plots(cx)))
            .on_action(cx.listener(|this, _: &TogglePanel, _, cx| this.toggle_panel(cx)))
            .on_action(cx.listener(|this, _: &AdjustPlot, _, cx| this.toggle_sidebar(cx)))
            .on_action(|_: &About, window, cx| {
                let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
                // It has one button, and nothing follows from it.
                drop(window.prompt(
                    gpui::PromptLevel::Info,
                    "cellview",
                    Some(version),
                    &["Close"],
                    cx,
                ));
            })
            // Without data these have nothing to act on, and the menu bar shows them grey.
            .when(self.active().read(cx).is_ready(), |d| {
                d.on_action(cx.listener(|this, _: &NewTab, window, cx| this.new_tab(window, cx)))
                    .on_action(cx.listener(|this, _: &AddToPlot, window, cx| {
                        this.active()
                            .update(cx, |tab, cx| tab.start_adding(window, cx))
                    }))
                    .on_action(cx.listener(|this, _: &SavePlot, window, cx| {
                        this.active().update(cx, |tab, cx| tab.export(window, cx))
                    }))
                    .on_action(cx.listener(|this, _: &CopyPlot, _, cx| {
                        this.active().update(cx, |tab, cx| tab.copy_plot(cx))
                    }))
                    .on_action(cx.listener(|this, _: &SaveScript, _, cx| {
                        this.active()
                            .update(cx, |tab, cx| tab.save_script("analysis.py", cx))
                    }))
                    .on_action(cx.listener(|this, _: &SaveNotebook, _, cx| {
                        this.active()
                            .update(cx, |tab, cx| tab.save_script("analysis.ipynb", cx))
                    }))
                    .on_action(cx.listener(|this, _: &Downstream, window, cx| {
                        this.analyse_in_front(window, cx);
                        this.analysis.update(cx, |tab, cx| tab.show_downstream(cx))
                    }))
                    .on_action(cx.listener(|this, _: &SaveData, _, cx| {
                        this.active()
                            .update(cx, |tab, cx| tab.save_data("cellview.h5ad", cx))
                    }))
                    .on_action(cx.listener(|this, _: &Analyse, _, cx| {
                        this.active().update(cx, |tab, cx| tab.analyse(cx))
                    }))
                    .on_action(cx.listener(|this, _: &ResetView, _, cx| {
                        this.active().update(cx, |tab, cx| {
                            tab.reset_zoom();
                            cx.notify();
                        })
                    }))
                    .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                        this.active().update(cx, |tab, cx| tab.magnify(1.25, cx))
                    }))
                    .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                        this.active().update(cx, |tab, cx| tab.magnify(0.8, cx))
                    }))
                    .on_action(cx.listener(|this, _: &AddToGrid, _, cx| {
                        this.active().update(cx, |tab, cx| tab.add_a_plot(cx))
                    }))
                    .on_action(cx.listener(|this, _: &SuggestTypes, window, cx| {
                        this.new_tab(window, cx);
                        this.active().update(cx, |tab, cx| tab.ask_for_tissue(cx));
                    }))
                    .on_action(
                        cx.listener(|this, a: &ShowPlot, window, cx| this.show(a.0, window, cx)),
                    )
            })
            .when(self.active().read(cx).can_save_markers(), |d| {
                d.on_action(cx.listener(|this, _: &SaveMarkers, _, cx| {
                    this.active().update(cx, |tab, cx| tab.save_markers(cx))
                }))
            })
            .on_action(|_: &ToggleFullScreen, window, _| window.toggle_fullscreen())
            .on_action(|_: &Minimize, window, _| window.minimize_window())
            .on_action(|_: &Zoom, window, _| window.zoom_window())
            // A window that draws its own frame is resized from its edges.
            .when(client_side, |d| {
                d.capture_any_mouse_down(|e, window, cx| {
                    if e.button != MouseButton::Left {
                        return;
                    }
                    if let Some(edge) = resize_edge(e.position, window.viewport_size()) {
                        cx.stop_propagation();
                        window.start_window_resize(edge);
                    }
                })
            })
            // Files dropped anywhere on the window are opened, several as samples to combine.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                let paths = paths.paths().to_vec();
                (this.active()).update(cx, |tab, cx| tab.take_paths(paths, window, cx));
            }))
            .child(self.title_bar(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.active()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::viewer::Seen;
    use gpui::{point, Modifiers, TestAppContext, VisualTestContext};

    fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
        // The engine answers from threads of its own.
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::input::bind_keys(cx);
            bind_keys(cx);
        });
        let (view, cx) = cx.add_window_view(|window, cx| Workspace::new(true, window, cx));
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        cx.run_until_parked();
        (view, cx)
    }

    /// Presses an element. Whether one is gone cannot be told by its bounds, which
    /// GPUI keeps after it is.
    #[track_caller]
    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        // What can be read about the analysis is at the right of it.
        const REPORT: [&str; 6] = [
            "view-code",
            "view-notebook",
            "view-plan",
            "view-data",
            "view-methods",
            "view-compare",
        ];
        if !REPORT.contains(&selector) && selector.starts_with("view-") {
            // A plot is chosen from a list in an empty tab, and from its icon in the analysis.
            let listed = cx.update(|window, cx| {
                let window = window.root::<Workspace>().unwrap().unwrap();
                let front = window.read(cx).active();
                let front = front.read(cx);
                front.analysing || front.is_empty() || front.seen().menu
            });
            if !listed {
                cx.update(|window, cx| {
                    let window = window.root::<Workspace>().unwrap().unwrap();
                    let front = window.read(cx).active().clone();
                    front.update(cx, |front, cx| front.change_plot(cx));
                });
                cx.run_until_parked();
            }
        }
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not on screen"));
        cx.simulate_mouse_move(bounds.center(), None, Modifiers::none());
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }

    /// Gives a group of the list another name, as a double-click on it does.
    #[track_caller]
    fn name(cx: &mut VisualTestContext, group: &'static str, name: &str) {
        let position = cx.debug_bounds(group).unwrap().center();
        for click_count in [1, 2] {
            cx.simulate_event(gpui::MouseDownEvent {
                position,
                button: MouseButton::Left,
                click_count,
                ..Default::default()
            });
            cx.simulate_event(gpui::MouseUpEvent {
                position,
                button: MouseButton::Left,
                click_count,
                ..Default::default()
            });
        }
        cx.run_until_parked();
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input(name);
        cx.simulate_keystrokes("enter");
    }

    fn seen(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> Seen {
        view.read_with(cx, |w, cx| w.active().read(cx).seen())
    }

    /// Waits for the engine, whose answers parking does not wait for.
    #[track_caller]
    fn until(
        view: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        what: &str,
        done: impl Fn(&Seen) -> bool,
    ) -> Seen {
        let start = std::time::Instant::now();
        loop {
            cx.run_until_parked();
            let now = seen(view, cx);
            if view.read_with(cx, |w, cx| w.active().read(cx).settled()) && done(&now) {
                return now;
            }
            assert!(
                start.elapsed() < Duration::from_secs(25),
                "waited in vain for {what}: {now:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[gpui::test]
    fn cutoffs_are_dragged_over_the_cells(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("dragged");
        std::fs::create_dir_all(&folder).unwrap();
        // A copy, so its analysis is not another test's.
        let data = folder.join("dragged.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        // With nothing else to see yet, the analysis starts at its first step.
        until(&view, cx, "the cells", |s| s.leaving == Some(0));
        assert!(cx.debug_bounds("page-cells").is_some());

        // The line for the most mitochondrial RNA waits at the right end, turned off.
        let from = cx.debug_bounds("line-max-mito").unwrap().center();
        let button = MouseButton::Left;
        cx.simulate_mouse_down(from, button, Modifiers::none());
        cx.simulate_mouse_move(from - point(px(100.), px(0.)), button, Modifiers::none());
        // They are counted while it is held, and the settings wait until it is let go.
        let held = until(&view, cx, "the cells that go", |s| s.leaving > Some(0));
        assert_eq!(held.params.max_mito, None);
        cx.simulate_mouse_up(from - point(px(100.), px(0.)), button, Modifiers::none());
        let set = until(&view, cx, "the count", |s| {
            s.passing.is_some_and(|n| n < 2700)
        });
        assert!(set.params.max_mito.is_some());
        assert_eq!(set.leaving.unwrap() + set.passing.unwrap(), 2700);

        // Let go beyond the end, out of the window, it is off again.
        let from = cx.debug_bounds("line-max-mito").unwrap().center();
        cx.simulate_mouse_down(from, button, Modifiers::none());
        cx.simulate_mouse_move(from + point(px(600.), px(0.)), button, Modifiers::none());
        cx.simulate_mouse_up(from + point(px(600.), px(0.)), button, Modifiers::none());
        let off = until(&view, cx, "all the cells", |s| s.leaving == Some(0));
        assert_eq!(off.params.max_mito, None);

        // What is changed in the panel moves the lines too.
        click(cx, "use-suggested");
        until(&view, cx, "the suggested ones", |s| s.leaving > Some(0));

        // After the analysis its map is shown, and the step is still there to go back to.
        assert!(cx.debug_bounds("cost").is_none());
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| {
            s.groups.len() > 1 && s.picture.is_some()
        });
        assert!(cx.debug_bounds("cost").is_some());
        click(cx, "step-filtering");
        until(&view, cx, "the cells again", |s| s.leaving > Some(0));
    }

    #[gpui::test]
    fn clusters_are_compared_before_they_are_used(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("finely");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("finely.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the cells", |s| s.leaving.is_some());
        // There are no clusters to compare yet.
        click(cx, "step-clustering");
        assert!(cx.debug_bounds("resolution-value").is_some());
        assert!(cx.debug_bounds("page-clusters").is_none());
        click(cx, "analyse");
        let made = until(&view, cx, "the analysis", |s| s.groups.len() > 1);

        click(cx, "step-clustering");
        let now = until(&view, cx, "the maps", |s| s.clusters.0.len() == 5);
        assert_eq!(now.clusters.0[2], made.groups.len());
        assert!(now.clusters.0.is_sorted() && now.clusters.0[0] < now.clusters.0[4]);
        // Nothing is looked for again until it is told to.
        assert_eq!(now.clusters.1, Vec::<f64>::new());
        click(cx, "find-again");
        let now = until(&view, cx, "them again", |s| !s.clusters.1.is_empty());
        assert_eq!(now.clusters.1.len(), made.groups.len());
        assert!(now.clusters.1.iter().all(|firm| (0. ..=1.).contains(firm)));

        // One that is looked at changes nothing until it is used.
        click(cx, "resolution-2.0");
        let now = until(&view, cx, "the finer ones", |_| true);
        assert_eq!((now.params.resolution, now.groups), (1., made.groups));
        let finer = now.clusters.0[4];
        click(cx, "use-clusters");
        let now = until(&view, cx, "them in use", |s| s.groups.len() == finer);
        assert_eq!((now.params.resolution, now.error), (2., None));
        // The step stays, and what was said of the clusters before is not said of these.
        assert_eq!(now.page, Some("clusters"));
        assert_eq!((now.clusters.0[4], now.clusters.1.len()), (finer, 0));
    }

    #[gpui::test]
    fn a_step_opens_to_its_settings_and_what_they_are_judged_by(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("steps");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("steps.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1100.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        // The first is open, over the page that is about it.
        until(&view, cx, "the cells", |s| s.leaving.is_some());
        assert!(cx.debug_bounds("min-genes-value").is_some());
        // Pressed again it closes, and what was in sight stays.
        click(cx, "step-filtering");
        let now = seen(&view, cx);
        assert_eq!((now.step, now.page), (None, Some("cells")));

        click(cx, "step-features");
        let now = until(&view, cx, "the genes", |s| s.picture.is_some());
        assert_eq!((now.view, now.error), (View::Highest, None));
        // There are no components yet: their settings open, with what was in sight.
        click(cx, "step-components");
        assert!(cx.debug_bounds("components-value").is_some());
        assert_eq!(seen(&view, cx).step.as_deref(), Some("Components"));
        let now = until(&view, cx, "the same plot", |_| true);
        assert_eq!((now.view, now.error), (View::Highest, None));

        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        // Now some were chosen, which says more of that step.
        click(cx, "step-features");
        let now = until(&view, cx, "the variable genes", |s| s.picture.is_some());
        assert_eq!((now.view, now.error), (View::Variable, None));
        click(cx, "step-components");
        let now = until(&view, cx, "the elbow", |s| s.picture.is_some());
        assert_eq!(now.view, View::Elbow);
        click(cx, "step-neighbours");
        let now = until(&view, cx, "the map", |s| s.picture.is_some());
        assert_eq!((now.view, now.error), (View::Embedding, None));
    }

    #[gpui::test]
    fn a_tsne_is_made_when_it_is_wanted(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("tsne");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("tsne.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        // Wide enough for the icons of the plots.
        cx.simulate_resize(gpui::size(px(1400.), px(1100.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the cells", |s| s.leaving.is_some());
        // There are no components to make it of yet, and pressing it does nothing.
        click(cx, "view-X_tsne");
        assert_eq!(seen(&view, cx).page, Some("cells"));
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "step-neighbours");
        click(cx, "neighbors-more");
        let changed = until(&view, cx, "the map", |_| true).params;

        // Beside the map there is, from the list of plots.
        click(cx, "tab-0");
        let umap = until(&view, cx, "the map", |s| s.picture.is_some());
        view.update(cx, |w, cx| {
            w.active().update(cx, |tab, cx| tab.add_a_plot(cx))
        });
        cx.run_until_parked();
        click(cx, "view-X_tsne");
        let now = until(&view, cx, "both", |s| s.grid.len() == 2);
        assert_eq!(now.error, None);
        assert!(now.grid[1].contains("t-SNE"), "{:?}", now.grid);
        // The clusters are the same, and so is what was being changed.
        assert_eq!(now.groups, umap.groups);
        assert!(changed.n_neighbors > 15.);
        assert_eq!(now.params.n_neighbors, changed.n_neighbors);

        // It is there from now on.
        click(cx, "view-X_tsne");
        let now = until(&view, cx, "the t-SNE", |s| s.view == View::Embedding);
        assert_eq!(now.error, None);
        assert!(now.drawn.contains("embedding:X_tsne"));
        assert_ne!(now.picture, umap.picture);
    }

    #[gpui::test]
    fn a_run_is_compared_with_the_one_before(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("compare");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        // Wide enough for the icons of the plots.
        cx.simulate_resize(gpui::size(px(1400.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the cells", |s| s.leaving.is_some());
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        // The icons stay in their place, whatever is between them, and cover nothing of it.
        let place = cx.debug_bounds("view-elbow").unwrap();
        let report = cx.debug_bounds("view-code").unwrap();
        let stage = cx.debug_bounds("stage").unwrap();
        assert!(cx.debug_bounds("plots").unwrap().right() <= stage.left());
        assert!(cx.debug_bounds("report").unwrap().left() >= stage.right());
        for id in [
            "view-elbow",
            "view-X_pca",
            "view-quality",
            "view-code",
            "view-notebook",
            "view-X_umap",
        ] {
            click(cx, id);
            until(&view, cx, id, |_| true);
            assert_eq!(cx.debug_bounds("view-elbow").unwrap(), place, "{id}");
            if seen(&view, cx).page.is_none() {
                assert_eq!(cx.debug_bounds("view-code").unwrap(), report, "{id}");
            }
        }
        // There is nothing to compare one run with.
        click(cx, "view-compare");
        assert_eq!(seen(&view, cx).page, None);
        click(cx, "step-clustering");
        until(&view, cx, "the clusters", |s| s.page == Some("clusters"));
        click(cx, "resolution-more");
        click(cx, "cluster");
        until(&view, cx, "the new clusters", |s| s.params.resolution > 1.);

        click(cx, "view-compare");
        let now = until(&view, cx, "the comparison", |s| s.runs.is_some());
        let (moved, settings) = now.runs.unwrap();
        assert_eq!(settings, ["Cluster resolution"]);

        // The run before is shown again, and the page is about the two the other way round.
        click(cx, "use-before");
        let now = until(&view, cx, "the run before", |s| {
            s.params.resolution == 1. && s.runs.is_some()
        });
        assert_eq!((now.page, now.runs.unwrap().0), (Some("compare"), moved));

        // Settings being changed stay when the other run is forgotten, and the page goes.
        click(cx, "resolution-more");
        click(cx, "drop-before");
        let now = until(&view, cx, "it to be gone", |s| s.page.is_none());
        assert_eq!((now.params.resolution, now.error), (1.1, None));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn the_version_is_told_from_the_menu_bar(cx: &mut TestAppContext) {
        let (_, cx) = open(cx);
        assert!(!cx.has_pending_prompt());
        cx.dispatch_action(About);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Close");
        assert!(!cx.has_pending_prompt());
    }

    #[gpui::test]
    fn the_methods_say_what_was_run_and_not_what_is_set(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("methods");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1000.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the cells", |s| s.leaving.is_some());
        // Nothing was done yet that could be told.
        click(cx, "view-methods");
        assert_ne!(seen(&view, cx).page, Some("methods"));
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "view-methods");
        let now = until(&view, cx, "the text", |s| s.methods.is_some());
        let before = now.methods.unwrap();
        assert!(before.contains("resolution of 1.0"), "{before}");
        click(cx, "copy-methods");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(copied.as_ref(), Some(&before));

        // A setting is not in it before it is run, and is then.
        click(cx, "step-clustering");
        until(&view, cx, "the clusters", |s| s.page == Some("clusters"));
        click(cx, "resolution-more");
        click(cx, "view-methods");
        let now = until(&view, cx, "the text", |s| s.methods.is_some());
        assert_eq!(now.methods.as_ref(), Some(&before));
        click(cx, "cluster");
        until(&view, cx, "the new clusters", |s| s.params.resolution > 1.);
        click(cx, "view-methods");
        let now = until(&view, cx, "the new text", |s| s.methods.is_some());
        assert!(now.methods.unwrap().contains("resolution of 1.1"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_question_leads_to_what_answers_it(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("questions");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the cells", |s| s.leaving.is_some());
        click(cx, "downstream");
        let before = seen(&view, cx);
        assert_eq!(before.page, Some("questions"));
        // All of them are in sight, over the bar.
        let last = cx.debug_bounds("ask-active-card").unwrap();
        assert!(last.bottom() < px(700.), "{last:?}");
        // What no analysis would bring is said even before one is run.
        let why = |s: &Seen, name: &str| {
            let mut all = s.unanswered.iter();
            all.find(|(q, _)| q == name).map(|(_, why)| *why)
        };
        assert_eq!(why(&before, "Markers"), Some("Run the analysis first"));
        assert!(why(&before, "Shares")
            .unwrap()
            .contains("column of samples"));

        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "downstream");
        let now = seen(&view, cx);
        let left: Vec<_> = now.unanswered.iter().map(|(q, _)| q.as_str()).collect();
        assert_eq!(left, ["Conditions", "Shares"]);

        // One is answered in the panel, beside the map.
        click(cx, "ask-order");
        let now = until(&view, cx, "the map", |s| s.picture.is_some());
        assert_eq!((now.page, now.view), (None, View::Embedding));
        // In sight, though it is at the end of a panel longer than the window.
        let start = cx.debug_bounds("start").unwrap();
        assert!(
            start.top() > px(0.) && start.bottom() < px(760.),
            "{start:?}"
        );
        assert!(view.read_with(cx, |w, _| w.analysing));

        // It is in the panel until it is closed, and no other is.
        assert!(cx.debug_bounds("find-active").is_none());
        click(cx, "close-analysis");
        assert!(!view.read_with(cx, |w, cx| w.active().read(cx).seen().further));

        // Others in a tab for plots.
        click(cx, "downstream");
        click(cx, "ask-markers");
        let now = until(&view, cx, "the markers", |s| s.picture.is_some());
        assert_eq!((now.view, now.error), (View::Markers, None));
        assert!(!view.read_with(cx, |w, _| w.analysing));
        click(cx, "analysis");
        assert_eq!(seen(&view, cx).page, Some("questions"));
        click(cx, "ask-types");
        let now = until(&view, cx, "the tissues", |s| s.picture.is_some());
        assert_eq!((now.view, now.menu), (View::Embedding, true));
        assert!(!view.read_with(cx, |w, _| w.analysing));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn the_sample_is_analysed_and_looked_at(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let (view, cx) = open(cx);
        // Wide enough for the icons of the plots.
        cx.simulate_resize(gpui::size(px(1400.), px(760.)));
        assert!(cx.debug_bounds("menu-save").is_none());
        for sample in &crate::ui::dataset::SAMPLES {
            assert!(cx.debug_bounds(sample.origin).is_some());
        }
        click(cx, "sample");

        // Raw counts: quality control first, and no groups to plot by.
        until(&view, cx, "the cells", |s| s.passing.is_some());
        click(cx, "view-quality");
        let now = until(&view, cx, "the sample", |s| s.passing.is_some());
        assert_eq!((now.cells, now.view), (Some(2700), View::Quality));
        assert_eq!(now.error, None);
        // They open in the tab for the analysis. The rest is in the other, not to be had yet.
        assert!(view.read_with(cx, |w, _| w.analysing));
        click(cx, "tab-0");
        click(cx, "view-violin");
        click(cx, "view-X_umap");
        assert_eq!(seen(&view, cx).view, View::Quality);
        click(cx, "analysis");
        assert_eq!(seen(&view, cx).view, View::Quality);
        let drawn = |s: &Seen| s.drawn.iter().cloned().collect::<Vec<_>>().join(" ");
        assert_eq!(drawn(&now), "quality");

        // A button that is only a picture says what it is once the pointer rests on it.
        assert!(cx.debug_bounds("tip").is_none());
        let icon = cx.debug_bounds("view-highest").unwrap().center();
        cx.simulate_mouse_move(icon, None, Modifiers::none());
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        assert!(cx.debug_bounds("tip").is_some());

        // The cutoffs are counted as they are changed, and drawn.
        let before = now.picture;
        click(cx, "use-suggested");
        let now = until(&view, cx, "fewer cells", |s| {
            s.passing.is_some_and(|n| n < 2700) && s.picture != before
        });
        let passing = now.passing;
        click(cx, "min-genes-more");
        assert_eq!(seen(&view, cx).params.min_genes, Some(250.));
        click(cx, "min-genes-less");
        // One is typed, and one is emptied.
        click(cx, "step-neighbours");
        click(cx, "neighbors-value");
        cx.simulate_input("20");
        cx.simulate_keystrokes("enter");
        assert_eq!(seen(&view, cx).params.n_neighbors, 20.);

        // The code follows the settings, and is there to be read while it runs.
        let told = until(&view, cx, "the code", |s| {
            let code = s.code.as_deref().unwrap_or("");
            code.contains("n_neighbors=20") && code.contains(">= 200)")
        });
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        click(cx, "view-code");
        click(cx, "copy-code");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text());
        assert_eq!(copied, told.code);
        // The same is there as a notebook.
        click(cx, "view-notebook");
        assert!(cx.debug_bounds("cell-0").is_some() && cx.debug_bounds("cell-5").is_some());
        // So do the plan, and what the data are made of.
        click(cx, "view-plan");
        click(cx, "copy-plan");
        let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text());
        assert!(copied.unwrap().contains("n_neighbors=20"));
        click(cx, "view-data");
        assert!(cx.debug_bounds("page-data").is_some());
        cx.simulate_resize(gpui::size(px(1180.), px(760.)));

        click(cx, "analyse");
        let start = std::time::Instant::now();
        while cx.debug_bounds("running-code").is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(25),
                "no code is shown"
            );
            std::thread::sleep(Duration::from_millis(5));
            cx.run_until_parked();
        }
        assert_eq!(seen(&view, cx).code, told.code);
        let now = until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        assert_eq!(now.view, View::Embedding);
        assert_eq!(now.by.as_deref(), Some("leiden"));
        assert_eq!(now.cells, passing);
        assert_eq!(now.error, None);

        // The plots here are adjusted at the right too. A page has nothing to adjust, so it has
        // that room.
        set(cx, "more-size");
        until(&view, cx, "larger points", |s| s.picture != now.picture);
        assert!(!seen(&view, cx).tune["size"].is_null());
        let side = cx.debug_bounds("sidebar").unwrap();
        // Between them is the strip of the pages.
        let beside = |cx: &mut VisualTestContext| {
            let strip = cx.debug_bounds("report").unwrap();
            assert!(strip.right() < side.left());
            side.left() - px(46.)
        };
        assert_eq!(cx.debug_bounds("stage").unwrap().right(), beside(cx));
        click(cx, "view-data");
        assert!(cx.debug_bounds("page-data").unwrap().right() > side.left());
        click(cx, "view-X_umap");
        assert_eq!(cx.debug_bounds("stage").unwrap().right(), beside(cx));

        // The tab for plots has turned to the map as well.
        click(cx, "tab-0");
        assert_eq!(until(&view, cx, "the map", |_| true).view, View::Embedding);

        // Every view is drawn, and each is another picture.
        let mut pictures = vec![now.picture];
        for id in [
            "view-X_pca",
            "view-violin",
            "view-density",
            "view-sizes",
            "view-tracks",
            "view-scatter",
            "view-highest",
            "view-variable",
            "view-dotplot",
            "view-heatmap",
            "view-matrix",
            "view-stacked",
            "view-volcano",
            "view-markers",
            "view-quality",
            "view-elbow",
        ] {
            click(cx, id);
            let now = until(&view, cx, id, |_| true);
            if id == "view-violin" {
                // No gene is chosen yet, and it says so.
                assert!(now.error.unwrap().contains("Search for a gene"));
                assert!(cx.debug_bounds("refused").is_some());
                click(cx, "copy-error");
                let copied = cx.read_from_clipboard().and_then(|item| item.text());
                assert_eq!(copied, seen(&view, cx).error);
                continue;
            }
            assert_eq!(now.error, None, "{id}");
            assert!(!pictures.contains(&now.picture), "{id}");
            pictures.push(now.picture);
            // Bars, tiles and boxes are read out as points are.
            let says = match id {
                "view-sizes" => "Cells",
                "view-heatmap" | "view-matrix" => "variable",
                "view-highest" => "Median",
                _ => "",
            };
            if !says.is_empty() {
                let mark = view.read_with(cx, |w, cx| w.active().read(cx).some_mark());
                cx.simulate_mouse_move(mark.expect(id), None, Modifiers::none());
                let tip = seen(&view, cx).hover.expect(id);
                assert!(tip.lines.iter().any(|(name, _)| name == says), "{tip:?}");
                assert!(tip.color.is_some(), "{id}");
            }
            if id == "view-quality" {
                // Its dots are all of one grey, which is seen in the picture.
                let mark = view.read_with(cx, |w, cx| w.active().read(cx).some_mark());
                cx.simulate_mouse_move(mark.unwrap(), None, Modifiers::none());
                let tip = seen(&view, cx).hover.expect("a card");
                let [_, r, g, b] = tip.color.unwrap().to_be_bytes();
                assert!(r.max(g).max(b) < 0x80, "{tip:?}");
            }
        }

        // What was drawn is told from what was not: the violins had no gene.
        let now = drawn(&seen(&view, cx));
        for key in ["embedding:X_umap", "embedding:X_pca", "tracks", "elbow"] {
            assert!(now.split(' ').any(|d| d == key), "{key}: {now}");
        }
        assert!(!now.contains("violin") && !now.contains("ridge"), "{now}");
        click(cx, "view-X_umap");
        until(&view, cx, "the map", |_| true);

        // A gene is found by a part of its name, and colours the cells.
        // Those that vary most are offered before a name is typed, and by the panel.
        for (keys, open) in [("secondary-f", true), ("escape", false), ("ctrl-f", true)] {
            cx.simulate_keystrokes(keys);
            assert_eq!(seen(&view, cx).listing, open, "{keys}");
        }
        // A press beside it closes it, and the keys still work after.
        cx.simulate_click(point(px(700.), px(700.)), Modifiers::default());
        assert!(!seen(&view, cx).listing);
        cx.simulate_keystrokes("secondary-f");
        let offered = seen(&view, cx);
        assert_eq!(offered.hits[..3], ["PPBP", "LYZ", "S100A9"]);
        assert!(cx.debug_bounds("offer-0").is_some());
        // The wheel over it leaves the plot behind as it is.
        let over = cx.debug_bounds("hit-0").unwrap().center();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: over,
            delta: gpui::ScrollDelta::Lines(point(0., 3.)),
            ..Default::default()
        });
        assert_eq!(seen(&view, cx).zoom, 1.);
        cx.simulate_input("cst3");
        assert!(cx.debug_bounds("hit-0").is_some());
        cx.simulate_keystrokes("enter");
        let now = until(&view, cx, "a gene", |_| true);
        assert_eq!(now.by.as_deref(), Some("CST3"));
        assert_eq!(
            (now.view, now.genes),
            (View::Embedding, vec!["CST3".into()])
        );
        assert!(!now.listing);

        // What is under the pointer is read out.
        let mark = view
            .read_with(cx, |w, cx| w.active().read(cx).some_mark())
            .expect("a cell");
        cx.simulate_mouse_move(mark, None, Modifiers::none());
        let tip = seen(&view, cx).hover.expect("a card");
        assert!(tip.lines.iter().any(|(name, _)| name == "CST3"), "{tip:?}");
        assert!(tip.color.is_some());
        cx.run_until_parked();
        // Beside it, on one side or the other.
        let card = cx.debug_bounds("hover").expect("a card");
        let away = [card.left() - mark.x, mark.x - card.right()]
            .into_iter()
            .chain([card.top() - mark.y, mark.y - card.bottom()])
            .filter(|gap| (*gap - px(14.)).abs() < px(1.));
        assert_eq!(away.count(), 2, "{card:?} for {mark:?}");

        // The wheel magnifies, and a double-click puts it back.
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: mark,
            delta: gpui::ScrollDelta::Lines(point(0., 6.)),
            ..Default::default()
        });
        assert!(seen(&view, cx).zoom > 1.2);
        let sharper = until(&view, cx, "a sharper plot", |_| true);
        assert_ne!(sharper.picture, now.picture);
        // Close by, the part in sight is drawn by itself, and again where it is moved to.
        let wheel = |cx: &mut VisualTestContext, lines: f32| {
            cx.simulate_event(gpui::ScrollWheelEvent {
                position: mark,
                delta: gpui::ScrollDelta::Lines(point(0., lines)),
                ..Default::default()
            });
        };
        for _ in 0..12 {
            wheel(cx, 6.);
        }
        assert_eq!(seen(&view, cx).zoom, 12.);
        let close = until(&view, cx, "the part in sight", |s| s.sharp.is_some());
        assert!(close.sharp.unwrap() >= 24., "{:?}", close.sharp);
        assert_eq!(close.error, None);
        // Away from the plot no further than half its size.
        for _ in 0..24 {
            wheel(cx, -6.);
        }
        assert_eq!(seen(&view, cx).zoom, 0.5);
        until(&view, cx, "the small plot", |s| s.sharp.is_none());
        click(cx, "reset-zoom");
        assert_eq!(seen(&view, cx).zoom, 1.);

        // Markers are found, and one is pressed.
        click(cx, "find-markers");
        until(&view, cx, "markers", |s| s.markers);
        // By another test they are found again, and the plots of them are drawn again.
        click(cx, "view-markers");
        let before = until(&view, cx, "the markers", |_| true).picture;
        click(cx, "test");
        click(cx, "test-1");
        assert_eq!(
            cx.update(|_, cx| cx.global::<Settings>().test.clone()),
            "t-test"
        );
        let now = until(&view, cx, "the other markers", |s| s.picture != before);
        assert_eq!(now.error, None);
        click(cx, "test");
        click(cx, "test-0");
        until(&view, cx, "the first markers", |s| s.picture == before);
        click(cx, "marker-0-0");
        let now = until(&view, cx, "a marker", |s| s.genes.len() == 2);
        assert_eq!(now.by.as_ref(), now.genes.last());

        // Two genes are enough for the plots that waited for them.
        for id in [
            "view-violin",
            "view-box",
            "view-ridge",
            "view-histogram",
            "view-genes",
            "view-blend",
            "view-pair",
        ] {
            click(cx, id);
            let now = until(&view, cx, id, |_| true);
            assert_eq!(now.error, None, "{id}");
            assert!(now.drawn.contains(&id["view-".len()..]), "{id}");
        }
        click(cx, "view-X_umap");
        until(&view, cx, "the map", |_| true);

        // The panel is put away, which leaves the plot more room, and is brought back.
        let before = cx.debug_bounds("stage").unwrap();
        click(cx, "sidebar-toggle");
        assert!(!theme::sidebar());
        assert!(cx.debug_bounds("stage").unwrap().size.width > before.size.width);
        click(cx, "adjust");
        assert!(theme::sidebar());
        assert_eq!(cx.debug_bounds("stage").unwrap(), before);
        until(&view, cx, "the plot", |_| true);

        // So is the one at the left. What goes wrong is said over the plot then.
        let tab = cx.debug_bounds("tab-0").unwrap();
        click(cx, "panel-toggle");
        let wide = cx.debug_bounds("stage").unwrap();
        assert_eq!(wide.left(), px(0.));
        assert_eq!(wide.right(), before.right());
        assert!(cx.debug_bounds("tab-0").unwrap().left() < tab.left());
        assert!(cx.debug_bounds("dismiss").is_none());
        view.update(cx, |w, cx| {
            w.active()
                .update(cx, |tab, cx| tab.fail("It went wrong", cx))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("dismiss").is_some());
        click(cx, "dismiss");
        assert_eq!(seen(&view, cx).error, None);
        click(cx, "panel-toggle");
        assert_eq!(cx.debug_bounds("stage").unwrap(), before);
        assert_eq!(cx.debug_bounds("tab-0").unwrap(), tab);
        until(&view, cx, "the plot beside the panel", |_| true);

        // A cluster is named; the names are a grouping of their own.
        name(cx, "group-0", "T cells");
        let now = until(&view, cx, "the name", |s| {
            s.groups.first().is_some_and(|g| g == "T cells")
        });
        assert_eq!(now.grouping.as_deref(), Some("annotation"));
        assert_eq!(now.error, None);

        // Dark is another picture of the same.
        cx.simulate_keystrokes("secondary-shift-d");
        let dark = until(&view, cx, "a dark plot", |s| s.picture != now.picture);
        assert_eq!(dark.error, None);
        cx.simulate_keystrokes("secondary-shift-d");
    }

    /// Presses something of the panel, on whichever of its small tabs it is.
    fn set(cx: &mut VisualTestContext, what: &str) {
        let what: &'static str = Box::leak(what.to_string().into_boxed_str());
        let shelf = cx.update(|window, cx| {
            let window = window.root::<Workspace>().unwrap().unwrap();
            window.read(cx).active().read(cx).shelf_of(what)
        });
        if let Some(shelf) = shelf {
            click(
                cx,
                Box::leak(format!("shelf-{}", shelf.name()).into_boxed_str()),
            );
        }
        click(cx, what);
    }

    #[gpui::test]
    fn a_comma_can_be_typed_for_the_decimals(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("commas");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        for (knob, text) in [
            ("max-mito-value", "7,5"),
            ("max-genes-value", "2,400"),
            ("resolution-value", "0,5"),
        ] {
            if knob == "resolution-value" {
                click(cx, "step-clustering");
            }
            click(cx, knob);
            cx.simulate_input(text);
            cx.simulate_keystrokes("enter");
        }
        let typed = seen(&view, cx).params;
        assert_eq!(
            (typed.max_mito, typed.resolution, typed.max_genes),
            (Some(7.5), 0.5, Some(2400.))
        );

        // An option of a plot is read alike.
        click(cx, "tab-0");
        click(cx, "view-scatter");
        until(&view, cx, "the plot", |s| s.view == View::Scatter);
        for (text, meant) in [("0,5", json!(0.5)), ("2,500", json!(2500))] {
            set(cx, "option-y_to");
            cx.simulate_input(text);
            cx.simulate_keystrokes("enter");
            assert_eq!(seen(&view, cx).tune["y_to"], meant);
        }
        until(&view, cx, "the axis", |_| true);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn genes_are_hidden_from_plots_and_stay_so_with_the_file(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("hidden");
        std::fs::create_dir_all(&folder).unwrap();
        let (data, other) = (folder.join("cells.h5ad"), folder.join("other.h5ad"));
        for to in [&data, &other] {
            std::fs::copy("samples/pbmc3k.h5ad", to).unwrap();
        }
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "tab-0");
        click(cx, "view-highest");
        let plain = until(&view, cx, "the plot", |s| s.view == View::Highest);
        assert!(cx.debug_bounds("hidden-genes").is_some());
        assert_eq!(plain.hides, None);

        // A kind with one press, and a gene of the plot with another.
        click(cx, "hide-kind-1");
        let now = until(&view, cx, "no ribosomal", |s| s.picture != plain.picture);
        assert!(now.hides.unwrap().contains("genes hidden"));
        click(cx, "hide-B2M");
        let both = until(&view, cx, "no B2M", |s| s.picture != now.picture);
        assert!(cx.debug_bounds("unhide-B2M").is_some());

        // It is kept with the file, and another file has none of it.
        view.update(cx, |w, cx| w.open_paths(vec![other], cx));
        let fresh = until(&view, cx, "the other", |s| s.passing.is_some());
        assert!(!fresh.picture.unwrap_or_default().contains("hidden"));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        let again = until(&view, cx, "the first", |s| s.hides.is_some());
        assert_eq!(again.hides, both.hides);

        // Brought back, the plot is the one it was.
        click(cx, "unhide-B2M");
        until(&view, cx, "B2M", |s| s.picture != again.picture);
        click(cx, "hide-kind-1");
        let back = until(&view, cx, "all of them", |s| s.hides.is_none());
        assert!(!back.picture.unwrap().contains("hidden"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_plot_is_adjusted_in_the_panel(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("adjusted");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        // Tall enough for every option of a plot to be in view.
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "tab-0");
        click(cx, "view-scatter");
        let plain = until(&view, cx, "the plot", |s| s.view == View::Scatter);
        assert!(cx.debug_bounds("adjustments").is_some());

        // Each kind of option draws the plot again, and put back it is as it was.
        let mut last = plain.clone();
        let mut changed = |cx: &mut VisualTestContext, what: &str| {
            last = until(&view, cx, what, |s| s.picture != last.picture);
            assert_eq!(last.error, None, "{what}");
            last.clone()
        };
        for what in [
            "option-correlation",
            "more-size",
            "less-size",
            "more-alpha",
            "less-alpha",
        ] {
            // The opacity is at its most already.
            if what != "more-alpha" {
                set(cx, what);
                changed(cx, what);
            }
        }
        set(cx, "option-x_trans");
        assert!(seen(&view, cx).menu);
        set(cx, "choice-x_trans-3");
        assert_eq!(changed(cx, "a scale").tune["x_trans"], "log10");
        set(cx, "option-title");
        cx.simulate_input("Every cell");
        cx.simulate_keystrokes("enter");
        assert_eq!(changed(cx, "a title").tune["title"], "Every cell");
        // Left without Enter, what was typed counts too.
        set(cx, "option-y_to");
        cx.simulate_input("3000");
        click(cx, "stage");
        assert_eq!(changed(cx, "an end").tune["y_to"], 3000);
        // What cannot be read changes nothing.
        set(cx, "option-y_to");
        cx.simulate_input("high");
        cx.simulate_keystrokes("enter");
        assert_eq!(seen(&view, cx).tune["y_to"], 3000);
        // An axis with nothing on it says so, and the panel is there to put it right.
        set(cx, "option-y_from");
        cx.simulate_input("90000");
        cx.simulate_keystrokes("enter");
        set(cx, "option-name-y_to");
        let none = until(&view, cx, "a refusal", |s| s.error.is_some());
        assert!(none.error.unwrap().contains("ends of the axis"));
        set(cx, "option-name-y_from");
        let now = changed(cx, "an end put back");
        assert!(now.tune.get("y_from").is_none());

        // Python is typed too: what works is drawn, and of the rest it is said why not.
        set(cx, "option-layers");
        cx.simulate_input("theme_bw()");
        cx.simulate_keystrokes("enter");
        assert_eq!(changed(cx, "a layer").tune["layers"], "theme_bw()");
        assert!(cx.debug_bounds("trouble-layers").is_none());
        set(cx, "option-layers");
        cx.simulate_input("geom_foo()");
        cx.simulate_keystrokes("enter");
        assert_eq!(changed(cx, "no layer").tune["layers"], "geom_foo()");
        assert!(cx.debug_bounds("trouble-layers").is_some());
        set(cx, "option-layers");
        cx.simulate_keystrokes("backspace enter");
        let now = changed(cx, "nothing typed");
        assert!(now.tune.get("layers").is_none());

        // There is a bar for finding what to add, and what needs a value waits for it.
        let listed = |cx: &mut VisualTestContext| {
            for _ in 0..600 {
                if let Some(all) = seen(&view, cx).additions.filter(|a| !a.is_empty()) {
                    return all;
                }
                cx.executor().allow_parking();
                std::thread::sleep(Duration::from_millis(50));
                cx.run_until_parked();
            }
            panic!("nothing to add")
        };
        cx.simulate_keystrokes("secondary-l");
        assert!(listed(cx).len() > 100);
        // The wheel over it moves the list, not the plot.
        let row = |cx: &mut VisualTestContext| cx.debug_bounds("addition-3").unwrap();
        let (before, zoom) = (row(cx), seen(&view, cx).zoom);
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: before.center(),
            delta: gpui::ScrollDelta::Lines(point(0., -3.)),
            ..Default::default()
        });
        assert!(row(cx).top() < before.top());
        assert_eq!(seen(&view, cx).zoom, zoom);
        cx.simulate_input("horizontal ref");
        assert_eq!(listed(cx)[0], "geom_hline");
        cx.simulate_keystrokes("enter");
        assert!(seen(&view, cx).additions.is_some());
        cx.simulate_input("500");
        cx.simulate_keystrokes("enter");
        let now = changed(cx, "a line");
        assert_eq!(now.tune["layers"], "geom_hline(yintercept=500)");
        assert!(now.additions.is_none());
        click(cx, "start-adding");
        listed(cx);
        cx.simulate_input("theme_bw");
        cx.simulate_keystrokes("enter");
        let both = changed(cx, "a theme").tune["layers"].clone();
        assert_eq!(both, "geom_hline(yintercept=500) + theme_bw()");
        // Each is taken away by itself, and the bar left without adding.
        click(cx, "take-away-0");
        assert_eq!(changed(cx, "the theme").tune["layers"], "theme_bw()");
        click(cx, "take-away-0");
        let now = changed(cx, "neither");
        assert!(now.tune.get("layers").is_none());
        cx.simulate_keystrokes("secondary-l escape");
        assert!(seen(&view, cx).additions.is_none());

        // The small tab chosen is kept with the rest.
        click(cx, "shelf-Labels");
        let session = view.read_with(cx, |w, cx| w.active().read(cx).session());
        assert_eq!(session["shelf"], "Labels");

        // It belongs to this plot, and is there on coming back to it.
        click(cx, "view-quality");
        let other = until(&view, cx, "another", |s| s.view == View::Quality);
        assert!(other.tune.is_null());
        click(cx, "view-scatter");
        let again = until(&view, cx, "the first", |s| s.view == View::Scatter);
        assert_eq!(again.picture, now.picture);
        let session = view.read_with(cx, |w, cx| w.active().read(cx).session());
        assert_eq!(session["tunes"]["scatter"], now.tune);

        // With the panel put away, the button under the plot brings it.
        cx.simulate_keystrokes("secondary-shift-a");
        click(cx, "adjust");
        until(&view, cx, "the panel", |_| true);
        click(cx, "untune");
        let reset = until(&view, cx, "the reset", |s| s.tune.is_null());
        assert_eq!(reset.picture, plain.picture);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn names_are_written_by_the_button_and_by_the_panel(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("names");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| {
            settings::change(cx, |s| s.labels = false);
            w.open_paths(vec![data.clone()], cx)
        });
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 2);
        click(cx, "tab-0");
        let map = |s: &Seen| s.view == View::Embedding && s.picture.is_some();
        let plain = until(&view, cx, "the map", map).picture;
        click(cx, "labels");
        let named = until(&view, cx, "the names", |s| s.picture != plain).picture;

        // Left out in the panel, they come back by one press of the button, and go by the next.
        set(cx, "option-names");
        let now = until(&view, cx, "no names", |s| s.picture != named);
        assert_eq!(now.tune["names"], false);
        click(cx, "labels");
        let now = until(&view, cx, "the names again", |s| s.picture == named);
        assert!(now.tune.get("names").is_none());
        click(cx, "labels");
        until(&view, cx, "no names", |s| s.picture == plain);

        // The plot is as large as the view also with them.
        click(cx, "labels");
        until(&view, cx, "the names", |s| s.picture == named);
        let before = cx.debug_bounds("stage").unwrap().size;
        cx.simulate_resize(gpui::size(px(1400.), px(1000.)));
        let now = until(&view, cx, "a wider plot", |s| s.picture != named);
        assert_eq!((now.error, now.zoom), (None, 1.));
        let after = cx.debug_bounds("stage").unwrap().size;
        assert!(after.width > before.width && after.height < before.height);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        until(&view, cx, "the plot as it was", |s| s.picture == named);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn the_view_keeps_its_room_between_the_panels(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("room");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1700.), px(800.)));
        view.update(cx, |w, cx| {
            settings::change(cx, |s| s.labels = true);
            w.open_paths(vec![data.clone()], cx)
        });
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 2);
        let widen = |cx: &mut VisualTestContext, to: f32| {
            let from = cx.debug_bounds("divider").unwrap().center();
            let to = point(px(to), from.y);
            cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
            cx.run_until_parked();
        };
        let resize = |cx: &mut VisualTestContext, width: f32| {
            cx.simulate_resize(gpui::size(px(width), px(800.)));
            cx.run_until_parked();
        };
        let stage = |cx: &mut VisualTestContext| cx.debug_bounds("stage").unwrap();
        // The view has a strip of icons at each side of the plot.
        const STRIP: f32 = 46.;
        widen(cx, 640.);
        assert_eq!(stage(cx).left(), px(641. + STRIP));

        // A smaller window takes it from the panel, so that every button stays in reach.
        for width in [1300., 1040., 980.] {
            resize(cx, width);
            let now = stage(cx);
            assert_eq!(now.size.width, px(359. - 2. * STRIP), "at {width}");
            assert_eq!(
                cx.debug_bounds("analysis").unwrap().left() + px(1. + STRIP),
                now.left()
            );
            for button in ["labels", "arrows", "bar"] {
                let at = cx.debug_bounds(button).unwrap();
                assert!(
                    at.left() >= now.left() && at.right() <= now.right(),
                    "{button}"
                );
            }
            let before = until(&view, cx, "the plot", |s| s.picture.is_some()).picture;
            click(cx, "labels");
            until(&view, cx, "a press that is heard", |s| s.picture != before);
        }
        // So does the other panel once it is brought back.
        resize(cx, 1040.);
        click(cx, "sidebar-toggle");
        assert_eq!(stage(cx).left(), px(641. + STRIP));
        click(cx, "sidebar-toggle");
        assert_eq!(stage(cx).size.width, px(359. - 2. * STRIP));
        // With room again it is as wide as it was made, and no wider than it was seen.
        resize(cx, 1700.);
        assert_eq!(stage(cx).left(), px(641. + STRIP));
        resize(cx, 1040.);
        widen(cx, 600.);
        assert_eq!(stage(cx).size.width, px(359. - 2. * STRIP));
        resize(cx, 1700.);
        assert_eq!(stage(cx).left(), px(381. + STRIP));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn spots_of_a_tissue_get_neither_names_nor_cell_types(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("spots");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("spots.h5ad");
        // As far apart as they were printed, on an image that is one grey.
        let made = std::process::Command::new(std::env::var("CELLVIEW_PYTHON").unwrap())
            .arg("-c")
            .arg(
                "import sys, anndata, numpy as np; \
                 d = anndata.read_h5ad('samples/pbmc3k.h5ad')[:900].copy(); \
                 d.obs['part'] = ['ab'[i % 2] for i in range(900)]; \
                 d.obsm['spatial'] = np.indices((30, 30)).reshape(2, -1).T * 10.0; \
                 d.uns['spatial'] = {'one': {'images': {'hires': \
                 np.full((300, 300, 3), 200, np.uint8)}, \
                 'scalefactors': {'tissue_hires_scalef': 1.0}}}; d.write_h5ad(sys.argv[1])",
            )
            .arg(&data)
            .status();
        assert!(made.unwrap().success());
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1300.)));
        view.update(cx, |w, cx| {
            settings::change(cx, |s| s.labels = true);
            w.open_paths(vec![data.clone()], cx)
        });
        until(&view, cx, "the file", |s| s.passing.is_some());
        // Among the plots of the analysis too.
        click(cx, "view-spatial");
        until(&view, cx, "the tissue", |s| s.picture.is_some());
        click(cx, "tab-0");
        click(cx, "view-spatial");
        let map = |s: &Seen| s.view == View::Embedding && s.by.as_deref() == Some("part");
        let now = until(&view, cx, "the tissue", |s| map(s) && s.picture.is_some());
        assert_eq!(now.error, None);

        // Names have no place there, as a group lies here and there, and types no meaning.
        assert!(cx.debug_bounds("labels").is_none());
        assert!(cx.debug_bounds("option-names").is_none());
        assert!(cx.debug_bounds("tissue").is_none());
        click(cx, "no-types");
        assert_eq!(seen(&view, cx).error, None);

        // The image is turned off over the plot.
        click(cx, "over-tissue");
        let bare = until(&view, cx, "no image", |s| s.picture != now.picture);
        assert_eq!(bare.tune["tissue"], false);
        click(cx, "over-tissue");
        until(&view, cx, "the image", |s| s.picture == now.picture);

        // It is said on the page of what can follow as well.
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 2);
        click(cx, "downstream");
        let why = seen(&view, cx).unanswered;
        assert!(why.contains(&("Types".into(), "Each spot holds several cells")));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn plots_are_put_into_a_grid_and_changed_there(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("grid");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1280.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);

        click(cx, "tab-0");
        until(&view, cx, "the tab for plots", |s| s.groups.len() > 1);
        // Violins are put beside the map, and then taken out to be changed.
        click(cx, "offer-0");
        cx.simulate_keystrokes("secondary-g");
        click(cx, "view-violin");
        let two = until(&view, cx, "the grid", |s| s.view == View::Grid);
        assert_eq!((two.error, two.grid.len()), (None, 2));
        click(cx, "panel-1");
        click(cx, "change-panel");
        until(&view, cx, "the violins", |s| s.view == View::Violin);
        // A layer that is added has settings of its own.
        set(cx, "option-mean");
        until(&view, cx, "the mean", |s| s.tune["mean"] == true);
        set(cx, "colors-mean_fill");
        assert!(seen(&view, cx).menu);
        set(cx, "color-mean_fill-2");
        let mean = until(&view, cx, "a colour", |s| !s.tune["mean_fill"].is_null());
        set(cx, "option-mean_color");
        cx.simulate_input("17a2b8");
        cx.simulate_keystrokes("enter");
        let typed = until(&view, cx, "a typed colour", |s| s.picture != mean.picture);
        assert_eq!(typed.tune["mean_color"], "#17a2b8");
        assert_eq!(typed.error, None);
        click(cx, "to-grid");
        let two = until(&view, cx, "the grid", |s| s.view == View::Grid);
        assert_eq!((two.error, two.grid.len()), (None, 2));
        cx.simulate_keystrokes("secondary-g");
        click(cx, "view-dotplot");
        let three = until(&view, cx, "three plots", |s| s.grid.len() == 3);
        assert_eq!(three.error, None);
        assert_ne!(three.picture, two.picture);

        // One of them is made wider, and moved, and changes what it shows.
        click(cx, "panel-0");
        set(cx, "more-grid_cols");
        let wide = until(&view, cx, "a wide plot", |s| s.picture != three.picture);
        assert_eq!(wide.error, None);
        click(cx, "down-0");
        let moved = until(&view, cx, "the order", |s| s.picture != wide.picture);
        assert_eq!(moved.grid[1], wide.grid[0]);
        click(cx, "panel-0");
        click(cx, "offer-3");
        let gene = until(&view, cx, "another gene", |s| s.picture != moved.picture);
        assert_ne!(gene.grid[0], moved.grid[0]);
        assert_eq!(gene.view, View::Grid);

        // Taken out to be changed, it goes back to its place.
        click(cx, "panel-1");
        click(cx, "change-panel");
        until(&view, cx, "the map alone", |s| s.view == View::Embedding);
        click(cx, "view-X_pca");
        click(cx, "to-grid");
        let back = until(&view, cx, "the grid again", |s| s.view == View::Grid);
        assert_eq!(back.grid.len(), 3);
        assert_eq!(back.error, None);

        // The whole has options too, and it is there when the program is started again.
        click(cx, "whole-grid");
        set(cx, "option-title");
        cx.simulate_input("All of it");
        cx.simulate_keystrokes("enter");
        let named = until(&view, cx, "a title", |s| s.picture != back.picture);
        assert_eq!(named.tune["title"], "All of it");
        let session = view.read_with(cx, |w, _| w.saved.clone());
        view.update_in(cx, |w, window, cx| w.bring_back(&session, window, cx));
        let again = until(&view, cx, "the same", |s| s.picture.is_some());
        assert_eq!((&again.grid, &again.tune), (&named.grid, &named.tune));
        // The cell of a plot that is taken out waits for another, until it is taken out too.
        click(cx, "remove-2");
        let less = until(&view, cx, "an empty cell", |s| s.picture != again.picture);
        assert_eq!((less.grid[2].as_str(), less.error), ("Empty", None));
        assert!(cx.debug_bounds("cell-2").is_some());
        click(cx, "remove-2");
        let less = until(&view, cx, "two plots", |s| s.grid.len() == 2);
        assert_eq!(less.error, None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The actions of the menu bar that nothing would answer now.
    fn dead(cx: &mut VisualTestContext) -> Vec<String> {
        fn walk(items: Vec<MenuItem>, window: &Window, cx: &mut App, dead: &mut Vec<String>) {
            for item in items {
                match item {
                    MenuItem::Submenu(menu) => walk(menu.items, window, cx, dead),
                    // The Edit menu is the text field's; the application's own is the app's.
                    MenuItem::Action {
                        name,
                        action,
                        os_action: None,
                    } if !window.is_action_available(action.as_ref(), cx)
                        && !cx.is_action_available(action.as_ref()) =>
                    {
                        dead.push(name.to_string())
                    }
                    _ => {}
                }
            }
        }
        cx.update(|window, cx| {
            let mut dead = Vec::new();
            for menu in menus() {
                walk(menu.items, window, cx, &mut dead);
            }
            dead
        })
    }

    #[gpui::test]
    fn whatever_can_be_pressed_does_something(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("pressed");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1100.)));

        // With nothing open, the menu bar shows grey what needs data, and only that.
        let grey = dead(cx);
        for name in [
            "Export Plot…",
            "Run the Analysis",
            "Zoom In",
            "Violin",
            "Heatmap",
        ] {
            assert!(grey.iter().any(|g| g == name), "{name}: {grey:?}");
        }
        for name in ["Open…", "New Window", "Find a Gene", "Dark Mode"] {
            assert!(!grey.iter().any(|g| g == name), "{name}");
        }
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "tab-0");

        // A plot that cannot be had yet says why.
        click(cx, "view-volcano");
        let error = seen(&view, cx).error.expect("a reason");
        assert!(error.contains("Run the analysis first"), "{error}");

        cx.simulate_keystrokes("secondary-r");
        let mut last = until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        assert_eq!(last.error, None);
        assert_eq!(dead(cx), Vec::<String>::new());

        // Each palette is another plot, and the panel has its colours. The menu stays.
        click(cx, "palette");
        for id in [
            "palette-aaas:default",
            "palette-d3:category10",
            "palette-d3:category20b",
        ] {
            click(cx, id);
            let now = until(&view, cx, id, |s| {
                s.picture != last.picture && s.hues != last.hues
            });
            assert!(now.menu, "{id}");
            assert_eq!(now.error, None);
            last = now;
        }
        // The wheel over it moves the menu, not the plot.
        let over = cx.debug_bounds("palette-aaas:default").unwrap().center();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: over,
            delta: gpui::ScrollDelta::Lines(point(0., 3.)),
            ..Default::default()
        });
        assert_eq!(seen(&view, cx).zoom, 1.);
        cx.simulate_keystrokes("escape");
        click(cx, "stage");
        assert!(!seen(&view, cx).menu);

        // Every switch over the plot, and of the menu a right-click on it opens.
        for id in [
            "labels",
            "arrows",
            "over-outline",
            "over-contours",
            "menu-labels",
            "menu-arrows",
        ] {
            if id.starts_with("menu-") {
                let middle = cx.debug_bounds("stage").unwrap().center();
                cx.simulate_mouse_down(middle, MouseButton::Right, Modifiers::none());
            }
            click(cx, id);
            last = until(&view, cx, id, |s| s.picture != last.picture);
        }

        // Copied, it is a picture of the same shape and larger, and nothing in the window changes.
        cx.simulate_keystrokes("secondary-shift-c");
        let mut copied = None;
        for _ in 0..600 {
            copied = cx.update(|_, cx| cx.read_from_clipboard());
            if copied.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            cx.run_until_parked();
        }
        let copied = copied.expect("a copy").into_entries().next();
        let Some(gpui::ClipboardEntry::Image(copied)) = copied else {
            panic!("no picture was copied");
        };
        let copied = image::load_from_memory(&copied.bytes).unwrap();
        let (across, down) = view.read_with(cx, |w, cx| w.active().read(cx).picture_size());
        let (wide, high) = (copied.width() as f32, copied.height() as f32);
        assert!(
            (wide.max(high) - across.max(down) / 96. * 300.).abs() < 3.,
            "{wide} {high}"
        );
        assert!((wide / high - across / down).abs() < 0.01, "{wide} {high}");
        assert_eq!(seen(&view, cx).error, None);

        // A group stands out when pressed, and no longer when pressed again.
        click(cx, "group-1");
        let lit = until(&view, cx, "a group", |s| s.picture != last.picture);
        assert_eq!(lit.lit.as_deref(), Some("1"));
        click(cx, "group-1");
        until(&view, cx, "all groups", |s| s.picture == last.picture);

        click(cx, "view-volcano");
        let first = until(&view, cx, "a plot of the kind", |s| s.view == View::Volcano);
        assert_eq!(first.error, None);
        // Two groups are compared, and change places when the other is chosen.
        assert_eq!(first.compared, (Some("1".into()), None));
        click(cx, "against");
        click(cx, "against-1");
        let two = until(&view, cx, "two groups", |s| s.picture != first.picture);
        assert_eq!(two.compared, (Some("1".into()), Some("0".into())));
        assert_eq!(two.error, None);
        click(cx, "group-0");
        let turned = until(&view, cx, "the other way", |s| s.picture != two.picture);
        assert_eq!(turned.compared, (Some("0".into()), Some("1".into())));
        click(cx, "against");
        click(cx, "against-0");
        let rest = until(&view, cx, "the rest", |s| s.picture != turned.picture);
        assert_eq!(rest.compared, (Some("0".into()), None));
        click(cx, "view-markers");
        until(&view, cx, "another", |s| s.view == View::Markers);

        // Numbers have colours of their own, for every plot that shows them.
        for id in [
            "view-dotplot",
            "view-matrix",
            "view-density",
            "view-scatter",
        ] {
            click(cx, id);
            let mut last = until(&view, cx, id, |_| true);
            click(cx, "palette");
            for ramp in ["ramp-brewer:Greens", "ramp-brewer:Blues"] {
                if cx.debug_bounds(ramp).is_none() {
                    panic!("{ramp} is not listed for {id}");
                }
                click(cx, ramp);
                last = until(&view, cx, ramp, |s| s.picture != last.picture);
            }
            click(cx, "stage");
        }

        // The menu bar shows a plot like the tabs do.
        cx.dispatch_action(ShowPlot(View::Sizes));
        let now = until(&view, cx, "the menu bar", |s| s.view == View::Sizes);
        assert_eq!(now.error, None);

        // Another tab follows a palette chosen here.
        cx.simulate_keystrokes("secondary-t");
        until(&view, cx, "another tab", |s| s.view == View::Grid);
        click(cx, "view-X_umap");
        until(&view, cx, "a map in it", |s| s.view == View::Embedding);
        cx.update(|_, cx| settings::change(cx, |s| s.palette = "igv:default".into()));
        click(cx, "tab-0");
        until(&view, cx, "the first tab", |s| {
            s.hues != now.hues && s.picture != now.picture
        });
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Picks a line of the Save menu, or a format of the card that exports a plot.
    #[track_caller]
    fn choose_saving(cx: &mut VisualTestContext, item: &'static str) {
        click(cx, "menu-save");
        if item.starts_with("format-") {
            click(cx, "save-plot");
            click(cx, item);
            click(cx, "export");
        } else {
            click(cx, item);
        }
    }

    /// Picks a line of the Save menu, names the file, and waits until it is there.
    #[track_caller]
    fn save(
        view: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        item: &'static str,
        path: &std::path::Path,
    ) {
        choose_saving(cx, item);
        let to = path.to_path_buf();
        cx.simulate_new_path_selection(move |_| Some(to));
        let there = path.with_extension(path.extension().unwrap_or("png".as_ref()));
        until(view, cx, item, |s| s.saved.as_deref() == Some(&there));
        assert!(there.exists(), "{item}");
    }

    #[gpui::test]
    fn everything_is_saved_and_opens_again(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("saved");
        std::fs::create_dir_all(&folder).unwrap();
        // A copy, so its analysis is not another test's.
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        // Tall enough for the whole panel, which is scrolled otherwise.
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());

        // An analysis that is stopped leaves things as they were.
        click(cx, "analyse");
        click(cx, "stop");
        let now = until(&view, cx, "the stop", |_| true);
        assert_eq!((now.cells, now.error), (Some(2700), None));

        cx.simulate_keystrokes("secondary-r");
        // While it runs, the step is named as the panel has it.
        let named = "Neighbours and UMAP, Clustering";
        let start = std::time::Instant::now();
        while seen(&view, cx).doing.as_deref() != Some(named) {
            assert!(start.elapsed() < Duration::from_secs(25), "never {named}");
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        // Finer clusters, without the rest of it again.
        click(cx, "step-clustering");
        for _ in 0..5 {
            click(cx, "resolution-more");
        }
        let before = seen(&view, cx).groups.len();
        click(cx, "cluster");
        let now = until(&view, cx, "finer clusters", |s| s.groups.len() > before);
        assert_eq!(now.params.resolution, 1.5);

        // Without an ending, a file gets that of its kind.
        save(&view, cx, "format-png", &folder.join("plot"));
        save(&view, cx, "format-svg", &folder.join("plot.svg"));
        save(&view, cx, "format-pdf", &folder.join("plot.pdf"));
        save(&view, cx, "save-markers", &folder.join("markers.csv"));
        save(&view, cx, "save-script", &folder.join("again.py"));
        save(&view, cx, "save-cpx", &folder.join("again.cpx"));
        save(&view, cx, "save-h5ad", &folder.join("again.h5ad"));

        for name in ["again.h5ad", "again.cpx"] {
            view.update(cx, |w, cx| w.open_paths(vec![folder.join(name)], cx));
            let again = until(&view, cx, name, |s| s.groups.len() > 1);
            assert_eq!((again.cells, again.view), (now.cells, View::Embedding));
            assert_eq!((again.groups, again.error), (now.groups.clone(), None));
        }
        // Each took the place of the last.
        assert_eq!(tabs(&view, cx).0, 1);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn going_back_to_the_file_is_undone(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("undone");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "tab-0");
        name(cx, "group-0", "T cells");
        let named = |s: &Seen| s.groups.first().is_some_and(|g| g == "T cells");
        let made = until(&view, cx, "the name", named);
        click(cx, "analysis");
        click(cx, "forget");
        until(&view, cx, "the file again", |s| s.cells == Some(2700));
        click(cx, "bring-back");
        let back = until(&view, cx, "the analysis again", named);
        assert_eq!((back.cells, &back.groups), (made.cells, &made.groups));
        assert_eq!(back.error, None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_file_has_one_window(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("once");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let mut second = cx.clone();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        let first = cx.update(|window, _| window.window_handle());

        // Opened in another window it is shown where it is, also by another name.
        let mut names = vec![data.clone()];
        #[cfg(unix)]
        {
            let link = folder.join("link.h5ad");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&data, &link).unwrap();
            names.push(link);
        }
        if folder.join("CELLS.h5ad").exists() {
            names.push(folder.join("CELLS.h5ad"));
        }
        let (other, two) = open(&mut second);
        for name in names {
            two.update(|window, _| window.activate_window());
            two.run_until_parked();
            assert!(two.update(|_, cx| cx.active_window()) != Some(first));
            other.update(two, |w, cx| w.open_paths(vec![name.clone()], cx));
            two.run_until_parked();
            assert!(two.update(|_, cx| cx.active_window()) == Some(first));
            let now = seen(&other, two);
            assert_eq!((now.cells, now.error), (None, None));
            // Nor is there an empty window for it.
            let windows = two.update(|_, cx| cx.windows().len());
            two.update(|_, cx| crate::open_window(Some(name), false, cx));
            assert_eq!(two.update(|_, cx| cx.windows().len()), windows);
        }

        cx.simulate_keystrokes("secondary-r");
        let made = until(&view, cx, "the analysis", |s| s.groups.len() > 1);

        // Closed in the middle of an analysis, it is opened by the other once that is done.
        cx.simulate_keystrokes("secondary-r");
        cx.update(|window, _| window.remove_window());
        drop(view);
        // What a test let go of is only gone with the next update.
        two.update(|_, _| {});
        other.update(two, |w, cx| w.open_paths(vec![data.clone()], cx));
        let now = until(&other, two, "the file in the other", |s| {
            s.passing.is_some()
        });
        assert_eq!((now.cells, now.error), (made.cells, None));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_file_from_finder_takes_the_free_window_or_a_new_one(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("handed");
        std::fs::create_dir_all(&folder).unwrap();
        let files = ["one.h5ad", "two.h5ad"].map(|name| folder.join(name));
        for file in &files {
            std::fs::copy("samples/pbmc3k.h5ad", file).unwrap();
        }
        let (view, cx) = open(cx);
        let [one, two] = files;
        let hand = |cx: &mut VisualTestContext, file: &PathBuf| {
            cx.update(|_, cx| {
                cx.defer({
                    let file = file.clone();
                    move |cx| crate::open_handed(vec![file], cx)
                })
            });
            cx.run_until_parked();
            cx.update(|_, cx| cx.windows().len())
        };
        assert_eq!(hand(cx, &one), 1);
        until(&view, cx, "the file", |s| s.passing.is_some());
        assert_eq!(hand(cx, &two), 2);
        // What is open already is only shown.
        assert_eq!(hand(cx, &one), 2);
        assert_eq!(hand(cx, &two), 2);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn new_names_are_shown_beside_those_of_the_file(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("named");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "tab-0");
        let first = |s: &Seen, name: &str| s.groups.first().is_some_and(|g| g == name);
        name(cx, "group-0", "OLD T cells");
        until(&view, cx, "the name", |s| first(s, "OLD T cells"));
        save(&view, cx, "save-h5ad", &folder.join("again.h5ad"));

        // The file has names now, and its clusters are given others.
        view.update(cx, |w, cx| {
            w.open_paths(vec![folder.join("again.h5ad")], cx)
        });
        until(&view, cx, "the export", |s| {
            s.saved.is_none() && s.passing.is_some()
        });
        click(cx, "tab-0");
        until(&view, cx, "its names", |s| first(s, "OLD T cells"));
        let color_by = |cx: &mut VisualTestContext, column: &str| {
            let front = view.read_with(cx, |w, _| w.active().clone());
            front.update(cx, |v, cx| v.color_by(column.into(), cx));
        };
        color_by(cx, "leiden");
        until(&view, cx, "the clusters", |s| first(s, "0"));
        name(cx, "group-0", "New T cells");
        let now = until(&view, cx, "the new name", |s| first(s, "New T cells"));
        assert_eq!(now.grouping.as_deref(), Some("annotation_2"));
        assert_eq!((&now.by, now.error), (&now.grouping, None));
        // Those can be changed, and so can those of the file, which does not touch them.
        name(cx, "group-0", "T cells");
        until(&view, cx, "another name", |s| first(s, "T cells"));
        color_by(cx, "annotation");
        until(&view, cx, "the names of the file", |s| {
            first(s, "OLD T cells")
        });
        name(cx, "group-0", "Old");
        let now = until(&view, cx, "a name for the old", |s| first(s, "Old"));
        assert_eq!(now.grouping.as_deref(), Some("annotation_annotation"));
        color_by(cx, "annotation_2");
        until(&view, cx, "the names given first", |s| first(s, "T cells"));

        // New clusters have no names, and are not shown by those of the file.
        cx.simulate_keystrokes("secondary-r");
        let now = until(&view, cx, "new clusters", |s| first(s, "0"));
        assert_eq!(now.grouping.as_deref(), Some("leiden"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_name_with_a_point_gets_the_ending_too(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("endings");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "tab-0");
        click(cx, "view-scatter");
        until(&view, cx, "the plot", |s| s.view == View::Scatter);

        for (item, typed, file) in [
            ("format-png", "plot.v2", "plot.v2.png"),
            ("format-svg", "sample1.5", "sample1.5.svg"),
            ("save-script", "again.v2", "again.v2.py"),
            ("save-notebook", "again.v2", "again.v2.ipynb"),
            ("save-h5ad", "again.v2", "again.v2.h5ad"),
            ("save-cpx", "sample1.5", "sample1.5.cpx"),
            // What the save can write as well is left as typed.
            ("format-png", "plot.PDF", "plot.PDF"),
            ("format-png", "plot.jpg", "plot.jpg"),
        ] {
            choose_saving(cx, item);
            let to = folder.join(typed);
            cx.simulate_new_path_selection(move |_| Some(to));
            let there = folder.join(file);
            until(&view, cx, file, |s| {
                s.error.is_some() || s.saved.as_ref() == Some(&there)
            });
            assert_eq!(seen(&view, cx).error, None, "{file}");
            assert!(there.exists(), "{file}");
        }

        // The dialog asked about the name typed. That of the whole name is there already, so it
        // is asked for again, and nothing is written until then.
        let taken = folder.join("taken.v2.png");
        for answer in [None, Some(taken.clone())] {
            std::fs::write(&taken, "mine").unwrap();
            choose_saving(cx, "format-png");
            let to = folder.join("taken.v2");
            cx.simulate_new_path_selection(move |_| Some(to));
            cx.run_until_parked();
            assert!(cx.did_prompt_for_new_path());
            assert_eq!(std::fs::read(&taken).unwrap(), b"mine");
            let replaced = answer.is_some();
            cx.simulate_new_path_selection(move |_| answer);
            until(&view, cx, "the answer", |s| {
                !replaced || s.saved.as_ref() == Some(&taken)
            });
            assert_eq!(std::fs::read(&taken).unwrap() != b"mine", replaced);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_plot_is_exported_from_a_card(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("exported");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "tab-0");
        click(cx, "view-scatter");
        until(&view, cx, "the plot", |s| {
            s.view == View::Scatter && s.picture.is_some()
        });

        // A press with the other button opens a menu, and that the card, with a picture of the file.
        let middle = cx.debug_bounds("stage").unwrap().center();
        cx.simulate_mouse_down(middle, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(middle, MouseButton::Right, Modifiers::none());
        let ready = |s: &Seen| s.export.is_some_and(|e| e.2);
        assert_eq!(seen(&view, cx).export, None);
        // Export is the last of its lines.
        let last = cx.debug_bounds("plot-export").unwrap().top();
        for line in ["plot-change", "plot-beside", "plot-layer"] {
            assert!(cx.debug_bounds(line).unwrap().top() < last, "{line}");
        }
        click(cx, "plot-export");
        let first = until(&view, cx, "the picture", ready).export.unwrap();
        assert_eq!(first.0, "PNG");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(seen(&view, cx).export, None);

        // ⌘S opens the same. A width is typed in a unit, and the height follows.
        cx.simulate_keystrokes("secondary-s");
        until(&view, cx, "the picture", ready);
        click(cx, "format-tiff");
        click(cx, "unit");
        click(cx, "unit-1");
        click(cx, "export-width");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("85");
        cx.simulate_keystrokes("enter");
        click(cx, "dots");
        click(cx, "dots-3");
        click(cx, "clear");
        let set = until(&view, cx, "the smaller picture", ready)
            .export
            .unwrap();
        assert_eq!((set.0, set.1 .0), ("TIFF", 2008.));
        // Enter exports, and a dialog that is put away leaves the card there.
        cx.simulate_keystrokes("enter");
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert!(seen(&view, cx).export.is_some());
        cx.simulate_keystrokes("enter");
        let there = folder.join("plot.tiff");
        let to = there.clone();
        cx.simulate_new_path_selection(move |_| Some(to));
        let now = until(&view, cx, "the file", |s| {
            s.error.is_some() || s.saved.as_ref() == Some(&there)
        });
        assert_eq!((now.error, now.export), (None, None));
        assert!(std::fs::read(&there).unwrap().starts_with(b"II*"));

        // The next is as the last was, but of the size of the plot in the window.
        cx.simulate_keystrokes("secondary-s");
        let next = until(&view, cx, "the picture", ready).export.unwrap();
        assert_eq!(next.0, "TIFF");
        assert!(next.1 .0 > first.1 .0);
        // What few need is folded.
        assert!(cx.debug_bounds("format-ggrs").is_none());
        click(cx, "advanced");
        click(cx, "format-ggrs");
        let code = until(&view, cx, "the picture", ready).export.unwrap();
        assert_eq!(code.0, "ggrs");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(seen(&view, cx).export, None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn cell_types_are_suggested_and_used(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("typed");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "step-clustering");
        for _ in 0..25 {
            click(cx, "resolution-more");
        }
        cx.simulate_keystrokes("secondary-r");
        let found = until(&view, cx, "the analysis", |s| s.groups.len() > 14);
        click(cx, "tab-0");

        // Of many groups the first are listed, until the rest is asked for.
        assert!(cx.debug_bounds("group-11").is_some());
        assert!(cx.debug_bounds("group-12").is_none());
        click(cx, "all-groups");
        assert!(cx.debug_bounds("group-12").is_some());

        // The model is not here, and is not fetched unasked.
        click(cx, "tissue");
        click(cx, "tissue-0");
        until(&view, cx, "the question", |_| true);
        let models = settings::home().join("models");
        let model = models.join("Immune_All_Low.pkl");
        let start = std::time::Instant::now();
        while cx.debug_bounds("no-model").is_none() {
            assert!(start.elapsed() < Duration::from_secs(25), "no question");
            until(&view, cx, "the question", |_| true);
        }
        assert!(!model.exists());
        click(cx, "no-model");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::copy("engine/test_model.pkl", &model).unwrap();
        click(cx, "tissue");
        click(cx, "tissue-0");
        while cx.debug_bounds("type-0").is_none() {
            assert!(start.elapsed() < Duration::from_secs(25), "no types");
            until(&view, cx, "the types", |_| true);
        }

        // One is used as the name, then the rest of those that are likely. Groups of one name
        // become one.
        let kinds = ["B cells", "Monocytes", "NK cells", "Other cells"];
        let named = |s: &Seen| {
            s.groups
                .iter()
                .filter(|g| kinds.contains(&g.as_str()))
                .count()
        };
        click(cx, "type-0");
        let one = until(&view, cx, "a name", |s| named(s) == 1);
        assert_eq!(one.groups.len(), found.groups.len());
        assert_eq!(one.grouping.as_deref(), Some("annotation"));
        click(cx, "use-types");
        let all = until(&view, cx, "the names", |s| named(s) == 4);
        assert!(all.groups.len() < 8, "{:?}", all.groups);
        assert_eq!(all.error, None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn cells_are_scored_for_genes_and_the_cell_cycle(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("scored");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| !s.groups.is_empty());
        click(cx, "tab-0");
        click(cx, "part-scores");

        // Nothing typed is said, and nothing is made of it.
        click(cx, "score-genes");
        until(&view, cx, "the answer", |s| s.scored.1.is_some());
        click(cx, "score-set");
        cx.simulate_input("cd3d, CD3E NOSUCH");
        click(cx, "score-name");
        cx.simulate_input("T cells");
        cx.simulate_keystrokes("enter");
        let made = until(&view, cx, "a score", |s| s.by.as_deref() == Some("T cells"));
        assert_eq!(made.scored, (vec!["T cells".to_string()], None));
        click(cx, "score-phases");
        let made = until(&view, cx, "the phases", |s| {
            s.by.as_deref() == Some("phase")
        });
        assert_eq!(made.groups, ["G1", "S", "G2M"]);
        assert_eq!(made.scored.0, ["T cells", "Cell cycle"]);
        click(cx, "score-0");
        until(&view, cx, "its picture", |s| {
            s.by.as_deref() == Some("T cells")
        });

        // Taken away, the cells are coloured by something that is there.
        click(cx, "drop-score-0");
        let left = until(&view, cx, "one score", |s| s.scored.0.len() == 1);
        assert_eq!(left.by.as_deref(), Some("leiden"));
        assert_eq!(left.error, None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn cells_are_put_in_order_in_the_analysis(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("ordered");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "analysis");
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 2);
        click(cx, "downstream");
        click(cx, "ask-order");
        // No start is guessed.
        assert!(cx.debug_bounds("order-cells").is_none());
        click(cx, "start");
        click(cx, "start-1");
        click(cx, "order-cells");
        let made = until(&view, cx, "the order", |s| s.order.is_some());
        let order = made.order.unwrap();
        assert_eq!(
            (order.len(), &order[0]),
            (made.groups.len(), &made.groups[1])
        );
        assert_eq!(made.by.as_deref(), Some("dpt_pseudotime"));
        assert_eq!((made.view, made.error), (View::Embedding, None));
        click(cx, "drop-order");
        let left = until(&view, cx, "no order", |s| s.order.is_none());
        assert_eq!(left.by.as_deref(), Some("leiden"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn what_is_active_is_listed_for_a_group(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("active");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "analysis");
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 2);
        click(cx, "downstream");
        click(cx, "ask-active");
        // Nothing is downloaded without asking.
        click(cx, "find-active");
        until(&view, cx, "the question", |s| s.active.0 == "asking");
        assert!(cx.debug_bounds("get-genes").is_some());
        let models = settings::home().join("models");
        std::fs::create_dir_all(&models).unwrap();
        let table = "source,target,weight\nWNT,LYZ,1.0\nWNT,CST3,1.0\nWNT,S100A8,1.0\n\
                     WNT,S100A9,1.0\nWNT,FCN1,1.0\n";
        std::fs::write(models.join("progeny-human.csv"), table).unwrap();
        click(cx, "no-genes");
        click(cx, "find-active");
        let found = until(&view, cx, "what is active", |s| s.active.0 == "found");
        assert_eq!(found.active.1, ["WNT"]);
        click(cx, "active-0");
        let shown = until(&view, cx, "its picture", |s| {
            s.by.as_deref() == Some("progeny_WNT")
        });
        assert_eq!((shown.view, shown.error), (View::Embedding, None));
        click(cx, "drop-active-0");
        let left = until(&view, cx, "the clusters", |s| {
            s.by.as_deref() == Some("leiden")
        });
        // What was found is still listed.
        assert_eq!(left.active.0, "found");
        let _ = std::fs::remove_file(models.join("progeny-human.csv"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_group_is_split_further_and_joined_again(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("split");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        let before = until(&view, cx, "the analysis", |s| !s.groups.is_empty());
        click(cx, "tab-0");

        // The group that was clicked is the one split, and it has parts in its place.
        click(cx, "group-1");
        click(cx, "split");
        click(cx, "split-now");
        let is_split = |s: &Seen| s.grouping.as_deref() == Some("leiden_split");
        let split = until(&view, cx, "the parts", |s| {
            is_split(s) && s.groups.len() > before.groups.len()
        });
        assert_eq!(split.by, split.grouping);
        assert_eq!(split.compared.0.as_deref(), Some("1,0"));
        let whole: Vec<_> = split.groups.iter().filter(|g| !g.contains(',')).collect();
        let others: Vec<_> = before.groups.iter().filter(|g| *g != "1").collect();
        assert_eq!(whole, others);

        // So coarsely that there are no parts, which is said, and nothing changes.
        click(cx, "group-0");
        click(cx, "split");
        for _ in 0..4 {
            click(cx, "split-less");
        }
        click(cx, "split-now");
        let kept = until(&view, cx, "the answer", |s| s.unsplit.is_some());
        assert_eq!(kept.groups, split.groups);

        click(cx, "group-1");
        click(cx, "join-again");
        let joined = until(&view, cx, "the clusters", |s| {
            s.grouping.as_deref() == Some("leiden") && s.groups == before.groups
        });
        assert_eq!(joined.compared.0.as_deref(), Some("1"));
        assert_eq!((joined.error, joined.unsplit), (None, None));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn samples_are_combined_from_a_table(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("combining");
        std::fs::create_dir_all(&folder).unwrap();
        let files = ["week8_a", "week9_b", "week9_c"].map(|n| folder.join(format!("{n}.h5ad")));
        for file in &files {
            std::fs::copy("samples/pbmc3k.h5ad", file).unwrap();
        }
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        let table = |cx: &mut VisualTestContext| {
            view.read_with(cx, |w, cx| w.active().read(cx).combining_seen(cx))
        };
        let take = |cx: &mut VisualTestContext, paths: Vec<PathBuf>| {
            view.update_in(cx, |w, window, cx| {
                let tab = w.active().clone();
                tab.update(cx, |tab, cx| tab.take_paths(paths, window, cx));
            });
        };
        let wait = |cx: &mut VisualTestContext, cells: usize| {
            let start = std::time::Instant::now();
            loop {
                cx.run_until_parked();
                let now = table(cx).unwrap();
                let named = now.names.iter().all(|n| !n.is_empty());
                if named && now.cells == vec![Some(2700); cells] {
                    return now;
                }
                assert!(start.elapsed() < Duration::from_secs(25), "{now:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };

        // Several files bring up the table, filled in by their names. One more joins them, once.
        take(cx, files[..2].to_vec());
        let two = wait(cx, 2);
        assert_eq!(two.names, ["week8_a", "week9_b"]);
        let weeks = vec!["8".to_string(), "9".to_string()];
        assert_eq!(two.columns, [("week".to_string(), weeks)]);
        take(cx, files[2..].to_vec());
        take(cx, files[2..].to_vec());
        assert_eq!(wait(cx, 3).columns[0].1, ["8", "9", "9"]);
        click(cx, "combine-drop-1");
        assert_eq!(table(cx).unwrap().names, ["week8_a", "week9_c"]);

        // What is typed goes down the column, and two samples cannot have one name.
        click(cx, "combine-name-0");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("one");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("one");
        click(cx, "combine-column");
        cx.simulate_input("dose");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("low");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("high");
        let doses = vec!["low".to_string(), "high".to_string()];
        assert_eq!(table(cx).unwrap().columns[1], ("dose".to_string(), doses));
        assert!(cx.debug_bounds("combine-progress").is_none());
        click(cx, "combine-go");
        assert!(cx.debug_bounds("combine-progress").is_some());
        let start = std::time::Instant::now();
        while table(cx).unwrap().error.is_none() {
            assert!(start.elapsed() < Duration::from_secs(25));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(table(cx).unwrap().error.unwrap().contains("called one"));
        click(cx, "combine-name-1");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("two");
        // Tab goes along the line.
        cx.simulate_keystrokes("tab tab");
        cx.simulate_input("much");
        assert_eq!(table(cx).unwrap().columns[1].1, ["low", "much"]);
        click(cx, "combine-go");
        let done = until(&view, cx, "the samples", |s| s.cells == Some(5400));
        assert_eq!((done.error, table(cx)), (None, None));

        // It is closed with nothing changed.
        take(cx, files[..2].to_vec());
        wait(cx, 2);
        click(cx, "combine-cancel");
        assert_eq!(table(cx), None);
        assert_eq!(seen(&view, cx).cells, Some(5400));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn public_data_are_searched_downloaded_and_opened(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        // A list that was fetched just now, so nothing is asked of CELLxGENE.
        let file = std::fs::canonicalize("samples/pbmc3k.h5ad").unwrap();
        let size = std::fs::metadata(&file).unwrap().len();
        let listed = |version: &str, title: &str, tissue: &str, size: u64| {
            serde_json::json!({
                "version": version, "title": title, "paper": "Doe et al. (2026) Cell", "doi": "10.1/x",
                "collection": "All of it", "page": "https://cellxgene.cziscience.com/collections/c",
                "tissue": [tissue, "neck"], "disease": ["normal"], "organism": ["Homo sapiens"],
                "assay": ["10x 3' v3"], "cells": 2700, "size": size, "published": "2026-12-18T17:53:45+00:00",
                "url": format!("file://{}", file.display().to_string().replace(' ', "%20")),
            })
        };
        let list = [
            listed("aaaaaaaa-0001", "Kidney", "kidney", size),
            listed("aaaaaaaa-0002", "Too large", "lung", u64::MAX / 8),
            listed("aaaaaaaa-0003", "Changed", "lung", size + 1),
            listed("aaaaaaaa-0004", "Blood", "blood", size),
        ];
        let folder = settings::home().join("cellxgene");
        std::fs::create_dir_all(&folder).unwrap();
        let list = serde_json::to_vec(&list).unwrap();
        settings::write_whole(&folder.join("list.json"), &list).unwrap();

        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(900.)));
        let sheet = |cx: &mut VisualTestContext| {
            view.read_with(cx, |w, cx| w.active().read(cx).public_seen())
        };
        let wait = |cx: &mut VisualTestContext| {
            let start = std::time::Instant::now();
            loop {
                cx.run_until_parked();
                let now = sheet(cx).unwrap();
                if now.known && now.title.is_some() && !now.working {
                    return now;
                }
                assert!(start.elapsed() < Duration::from_secs(25), "{now:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let search = |cx: &mut VisualTestContext, words: &str| {
            cx.simulate_keystrokes("secondary-a");
            cx.simulate_input(words);
            cx.run_until_parked();
            let now = sheet(cx).unwrap();
            (now.found, now.title)
        };
        click(cx, "public-data");
        assert_eq!(wait(cx).found, 4);
        // Every word counts, whatever it is said of, and so do the names biologists use.
        assert_eq!(search(cx, "LUNG human doe"), (2, Some("Too large".into())));
        assert_eq!(search(cx, "lung mouse"), (0, None));

        // One the disk cannot take is not begun, and one that is not what was listed is not opened.
        search(cx, "lung");
        cx.simulate_keystrokes("enter");
        assert!(!sheet(cx).unwrap().working);
        cx.simulate_keystrokes("down enter");
        assert!(sheet(cx).unwrap().working);
        let refused = wait(cx);
        assert!(refused.error.unwrap().contains("another file"));
        assert_eq!((refused.here, refused.part), (false, None));
        assert!(!folder.join("aaaaaaaa-0003").exists());

        cx.simulate_keystrokes("secondary-a backspace");
        cx.run_until_parked();
        click(cx, "public-3");
        click(cx, "public-go");
        assert!(cx.debug_bounds("public-progress").is_some());
        let start = std::time::Instant::now();
        while let Some(now) = sheet(cx) {
            assert!(
                now.error.is_none() && start.elapsed() < Duration::from_secs(25),
                "{now:?}"
            );
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        let done = until(&view, cx, "the dataset", |s| s.cells == Some(2700));
        assert_eq!(done.error, None);
        assert!(folder.join("aaaaaaaa-0004").join("Blood.cpx").is_file());

        // It is known to be here from then on.
        view.update_in(cx, |w, window, cx| {
            let tab = w.active().clone();
            tab.update(cx, |tab, cx| tab.search_public(window, cx));
        });
        wait(cx);
        search(cx, "blood");
        assert!(sheet(cx).unwrap().here);
        click(cx, "public-cancel");
        assert_eq!(sheet(cx), None);
        assert_eq!(seen(&view, cx).cells, Some(2700));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_gene_is_shown_on_a_map_beside_a_plot_without_a_place_for_it(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("beside");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 2);
        cx.dispatch_action(ShowPlot(View::Volcano));
        until(&view, cx, "the volcano", |s| {
            s.view == View::Volcano && s.picture.is_some()
        });
        let tabs = |cx: &mut VisualTestContext| {
            view.read_with(cx, |w, cx| {
                let views = w.tabs.iter().map(|t| t.read(cx).seen().view);
                (w.active, views.collect::<Vec<_>>())
            })
        };
        let (at, before) = tabs(cx);

        // The volcano stays, with the map in a tab after it.
        click(cx, "offer-0");
        let map = until(&view, cx, "the map", |s| {
            s.view == View::Embedding && s.picture.is_some()
        });
        let first = map.by.unwrap();
        assert_ne!(first, "leiden");
        let (now, after) = tabs(cx);
        assert_eq!((now, after.len()), (at + 1, before.len() + 1));
        assert_eq!(after[at], View::Volcano);

        // The next one is shown in the same tab, and so is a column.
        let back = |cx: &mut VisualTestContext| {
            view.update_in(cx, |w, window, cx| w.activate(at, window, cx));
            until(&view, cx, "the volcano again", |s| s.view == View::Volcano)
        };
        back(cx);
        click(cx, "offer-1");
        let other = until(&view, cx, "another gene", |s| s.view == View::Embedding);
        assert_ne!(other.by.as_ref(), Some(&first));
        assert_eq!(tabs(cx), (now, after.clone()));
        back(cx);
        view.update(cx, |w, cx| {
            w.active()
                .update(cx, |tab, cx| tab.choose_column("n_genes_by_counts", cx))
        });
        let column = until(&view, cx, "the column", |s| s.view == View::Embedding);
        assert_eq!(column.by.as_deref(), Some("n_genes_by_counts"));
        assert_eq!(tabs(cx), (now, after));

        // A plot of genes takes one itself.
        cx.dispatch_action(ShowPlot(View::Violin));
        until(&view, cx, "the violins", |s| s.view == View::Violin);
        let (at, before) = tabs(cx);
        click(cx, "offer-2");
        until(&view, cx, "one more", |s| s.view == View::Violin);
        assert_eq!(tabs(cx), (at, before));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn the_bar_under_the_view_stays_on_one_row(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("narrow");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1600.), px(760.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the analysis", |s| s.groups.len() > 2);
        click(cx, "analysis");
        click(cx, "view-X_umap");
        let map = |s: &Seen| s.view == View::Embedding && s.picture.is_some();
        until(&view, cx, "the map", map);
        let bar = |cx: &mut VisualTestContext, width: f32| {
            cx.simulate_resize(gpui::size(px(width), px(760.)));
            cx.run_until_parked();
            cx.debug_bounds("bar").unwrap()
        };
        let whole = bar(cx, 1600.);
        let mut before = whole.size.width;
        for width in [1180., 1080., 980.] {
            let now = bar(cx, width);
            assert_eq!(now.size.height, whole.size.height, "at {width}");
            assert!(now.size.width <= before && now.right() < px(width - 300.));
            before = now.size.width;
        }
        // The plots are beside it in the smallest window too.
        cx.simulate_resize(gpui::size(px(980.), px(480.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("view-X_pca").unwrap().bottom() < px(480.));
        click(cx, "view-X_pca");
        until(&view, cx, "the other map", map);
        let session = view.read_with(cx, |w, cx| w.active().read(cx).session());
        assert_eq!(session["embedding"], "X_pca");
        assert_eq!(
            cx.debug_bounds("bar").unwrap().size.height,
            whole.size.height
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn what_a_tooltip_says_is_picked_from_a_list(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("telling");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        until(&view, cx, "the map", |s| {
            s.view == View::Embedding && s.by.as_deref() == Some("leiden") && s.picture.is_some()
        });
        let told = |cx: &mut VisualTestContext, all: &[&str]| {
            until(&view, cx, "the names", |s| s.told.1 == all)
        };

        // The columns come first, without those the plot has. The list stays open for another.
        click(cx, "shelf-Labels");
        click(cx, "tell");
        let (listed, _) = seen(&view, cx).told;
        assert_eq!(listed[0], "n_genes_by_counts");
        assert!(listed.len() > 20 && !listed.contains(&"leiden".into()));
        click(cx, "tell-0");
        cx.simulate_input("ms4a1");
        assert_eq!(seen(&view, cx).told.0[0], "MS4A1");
        cx.simulate_keystrokes("enter");
        let both = told(cx, &["n_genes_by_counts", "MS4A1"]);
        assert_eq!(both.tune["tip_also"], "n_genes_by_counts, MS4A1");
        assert_eq!(both.error, None);
        assert!(!both.told.0.is_empty() && !both.told.0.contains(&"n_genes_by_counts".into()));
        cx.simulate_keystrokes("escape");
        assert!(seen(&view, cx).told.0.is_empty());

        // Each is left out by itself.
        click(cx, "told-0");
        told(cx, &["MS4A1"]);
        click(cx, "told-0");
        assert!(told(cx, &[]).tune.get("tip_also").is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A file as others leave it: clusters, a map and the logarithms of some genes, with the counts
    /// of all in .raw.
    fn processed_file(data: &std::path::Path) {
        let made = std::process::Command::new(std::env::var("CELLVIEW_PYTHON").unwrap())
            .arg("-c")
            .arg(
                "import sys, anndata, numpy as np; \
                 d = anndata.read_h5ad('samples/pbmc3k.h5ad')[:600].copy(); d.raw = d; \
                 d = d[:, ::4].copy(); d.X = d.X.astype(np.float32).log1p(); \
                 d.obs['louvain'] = ['abc'[i % 3] for i in range(600)]; \
                 d.obsm['X_umap'] = np.random.default_rng(0).normal(size=(600, 2)); \
                 d.write_h5ad(sys.argv[1])",
            )
            .arg(data)
            .status();
        assert!(made.unwrap().success());
    }

    #[gpui::test]
    fn the_steps_are_an_offer_for_processed_data(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("processed");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        processed_file(&data);
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        let drawn = |s: &Seen| s.picture.is_some();
        let now = until(&view, cx, "the file", drawn);
        // Neither the steps nor what runs them, but what follows them.
        assert_eq!((now.step, now.error), (None, None));
        assert!(cx.debug_bounds("processed").is_some());
        assert!(cx.debug_bounds("downstream").is_some());
        for none in ["step-features", "analyse"] {
            assert!(cx.debug_bounds(none).is_none(), "{none}");
        }

        // They are there when asked for, with none open, also when the file is opened again.
        click(cx, "process-again");
        assert!(cx.debug_bounds("step-features").is_some());
        assert_eq!(seen(&view, cx).step, None);
        let wanted = |w: &Workspace, cx: &App| {
            let session = w.analysis.read(cx).session();
            session["reprocessing"] == true
        };
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        cx.run_until_parked();
        until(&view, cx, "the file again", |s| {
            drawn(s) && s.side.is_some()
        });
        assert!(view.read_with(cx, |w, cx| wanted(w, cx)));
        // And at the next start, where the tabs are there before the data.
        let session = view.read_with(cx, |w, _| w.saved.clone());
        view.update_in(cx, |w, window, cx| w.bring_back(&session, window, cx));
        until(&view, cx, "the next start", |s| {
            drawn(s) && s.side.is_some()
        });
        assert!(view.read_with(cx, |w, cx| wanted(w, cx)));
        // Another file has none of it.
        let other = folder.join("other.h5ad");
        processed_file(&other);
        view.update(cx, |w, cx| w.open_paths(vec![other], cx));
        until(&view, cx, "another file", |s| drawn(s) && s.side.is_some());
        assert!(!view.read_with(cx, |w, cx| wanted(w, cx)));
        click(cx, "process-again");
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| {
            drawn(s) && s.by.as_deref() == Some("leiden")
        });
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn raw_is_turned_to_and_back(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("sides");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        processed_file(&data);
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        let shown = |s: &Seen, side: &str| s.side.as_deref() == Some(side) && s.picture.is_some();
        until(&view, cx, "the file", |s| shown(s, "X"));
        click(cx, "tab-0");
        let x = until(&view, cx, "its groups", |s| {
            s.groups.len() == 3 && s.picture.is_some()
        });

        // Each side has the plots and the analysis that were made there.
        click(cx, "side-raw");
        until(&view, cx, ".raw", |s| shown(s, "raw"));
        cx.simulate_keystrokes("secondary-r");
        let raw = until(&view, cx, "the analysis", |s| {
            s.by.as_deref() == Some("leiden") && s.picture.is_some()
        });
        assert_eq!((&raw.side, &raw.error), (&Some("raw".into()), &None));
        let origin = |cx: &mut VisualTestContext| {
            view.read_with(cx, |w, cx| w.set.read(cx).known().origin.clone().unwrap())
        };
        assert!(origin(cx).ends_with("cells.h5ad#side=raw"));
        click(cx, "side-x");
        let back = until(&view, cx, "X again", |s| {
            shown(s, "X") && s.groups.len() == 3
        });
        assert_eq!((&back.by, &back.groups), (&x.by, &x.groups));
        assert!(origin(cx).ends_with("cells.h5ad"));
        // A press on the one shown opens nothing.
        click(cx, "side-x");
        assert!(view.read_with(cx, |w, cx| w.set.read(cx).known().busy.is_none()));
        click(cx, "side-raw");
        let again = until(&view, cx, ".raw again", |s| {
            shown(s, "raw") && !s.groups.is_empty()
        });
        assert_eq!((again.by, again.groups), (raw.by, raw.groups));

        // The file alone is the side shown last.
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| {
            shown(s, "raw") && !s.groups.is_empty()
        });
        assert!(origin(cx).ends_with("cells.h5ad#side=raw"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_subset_has_an_analysis_of_its_own(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("subset");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-r");
        let whole = until(&view, cx, "the analysis", |s| !s.groups.is_empty());
        click(cx, "tab-0");
        assert!(cx.debug_bounds("subsets").is_none());

        // The group that was chosen is in the card already, and can be left out for another.
        click(cx, "group-1");
        click(cx, "subset");
        click(cx, "subset-group-0");
        click(cx, "subset-add");
        click(cx, "subset-add-0");
        cx.simulate_keystrokes("escape");
        click(cx, "subset");
        click(cx, "subset-add");
        click(cx, "subset-add-0");
        cx.simulate_input("Two");
        click(cx, "subset-go");
        let named = |s: &Seen, name: &str| s.subsets.1.as_deref() == Some(name);
        let two = until(&view, cx, "its analysis", |s| {
            named(s, "Two") && s.code.is_some() && s.by.as_deref() == Some("leiden")
        });
        assert!(two.cells < whole.cells, "{:?}", two.cells);
        assert_eq!(two.error, None);
        assert_eq!(two.params.min_genes, None);
        assert_ne!(two.groups, whole.groups);

        // All cells are as they were left, and so is the subset, without another run.
        click(cx, "subsets");
        click(cx, "all-cells");
        let back = until(&view, cx, "all cells", |s| {
            s.subsets.1.is_none() && !s.groups.is_empty() && s.picture.is_some()
        });
        assert_eq!((back.cells, &back.groups), (whole.cells, &whole.groups));
        assert_eq!(back.params, whole.params);
        click(cx, "subsets");
        click(cx, "subset-0");
        let again = until(&view, cx, "the subset", |s| {
            named(s, "Two") && !s.groups.is_empty() && s.picture.is_some()
        });
        assert_eq!((again.cells, &again.groups), (two.cells, &two.groups));

        // Another name, and gone once that was confirmed.
        click(cx, "subsets");
        click(cx, "rename-subset-0");
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input("Both");
        cx.simulate_keystrokes("enter");
        until(&view, cx, "the name", |s| named(s, "Both"));
        click(cx, "all-cells");
        until(&view, cx, "all cells", |s| {
            s.subsets.1.is_none() && !s.groups.is_empty()
        });
        click(cx, "subsets");
        click(cx, "ask-drop-subset-0");
        assert_eq!(seen(&view, cx).subsets.0, ["Both"]);
        click(cx, "drop-subset");
        let gone = until(&view, cx, "none", |s| s.subsets.0.is_empty());
        assert_eq!((gone.cells, gone.error), (whole.cells, None));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn doublets_are_marked_and_then_removed(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("doublets");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());

        // There is nothing to do with them until they are looked for.
        click(cx, "step-doublets");
        assert!(cx.debug_bounds("remove-doublets").is_none());
        click(cx, "doublets-more");
        assert_eq!(seen(&view, cx).params.doublets, Some(5.));
        // This file has no samples to choose from.
        assert!(cx.debug_bounds("doublet-batch").is_none());
        // One step is open at a time, with its own settings.
        assert!(cx.debug_bounds("flavor").is_none());
        click(cx, "step-features");
        assert_eq!(seen(&view, cx).step.as_deref(), Some("Features"));
        click(cx, "flavor");
        click(cx, "flavor-2");
        click(cx, "step-neighbours");
        click(cx, "metric");
        click(cx, "metric-1");
        let p = seen(&view, cx).params;
        assert_eq!((&*p.flavor, &*p.metric), ("seurat_v3", "cosine"));
        assert!(cx.debug_bounds("analysed").is_none());
        click(cx, "analyse");
        let marked = until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        assert_eq!((marked.cells, marked.error), (marked.passing, None));
        assert_eq!(marked.params.metric, "cosine");
        // What is done is not asked for again until something is changed.
        assert!(cx.debug_bounds("analysed").is_some());

        click(cx, "step-doublets");
        click(cx, "remove-doublets");
        click(cx, "analyse");
        let now = until(&view, cx, "fewer cells", |s| s.cells != s.passing);
        assert!(now.cells < marked.cells);
        assert_eq!(now.error, None);

        // All of it is put back at once.
        click(cx, "defaults");
        let p = seen(&view, cx).params;
        assert_eq!((&*p.flavor, &*p.metric), ("seurat", "euclidean"));
        assert_eq!((p.doublets, p.min_genes), (None, Some(200.)));
    }

    #[gpui::test]
    fn samples_are_chosen_to_look_within_and_to_correct_for(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("batches");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        let made = std::process::Command::new(std::env::var("CELLVIEW_PYTHON").unwrap())
            .arg("-c")
            .arg(
                "import sys, anndata; d = anndata.read_h5ad('samples/pbmc3k.h5ad'); \
                 d.obs['donor'] = ['ab'[i % 2] for i in range(d.n_obs)]; d.write_h5ad(sys.argv[1])",
            )
            .arg(&data)
            .status();
        assert!(made.unwrap().success());
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1500.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());

        click(cx, "step-doublets");
        click(cx, "doublets-more");
        click(cx, "doublet-batch");
        click(cx, "doublet-batch-1");
        click(cx, "step-components");
        click(cx, "batch");
        assert!(seen(&view, cx).menu);
        click(cx, "batch-1");
        let now = seen(&view, cx);
        assert!(!now.menu);
        assert_eq!(now.params.doublet_batch.as_deref(), Some("donor"));
        assert_eq!(now.params.batch.as_deref(), Some("donor"));
        click(cx, "batch");
        click(cx, "batch-0");
        assert_eq!(seen(&view, cx).params.batch, None);
        click(cx, "batch");
        click(cx, "batch-1");
        click(cx, "analyse");
        let now = until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        assert_eq!(
            (now.error, now.params.batch.as_deref()),
            (None, Some("donor"))
        );
        click(cx, "tab-0");
        click(cx, "view-X_pca_harmony");
        let now = until(&view, cx, "the corrected components", |_| true);
        assert_eq!(now.error, None);
        assert!(now.drawn.contains("embedding:X_pca_harmony"));
    }

    #[gpui::test]
    fn a_file_that_cannot_be_read_says_so(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.simulate_input("/nowhere/cells.h5ad");
        cx.simulate_keystrokes("enter");
        assert!(seen(&view, cx).error.unwrap().contains("There is no"));
        assert!(cx.debug_bounds("error").is_some());
        // All of it is copied with one press, which shows for a moment.
        assert!(cx.debug_bounds("copied").is_none());
        click(cx, "copy-error");
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied, seen(&view, cx).error);
        assert!(cx.debug_bounds("copied").is_some());
        if !crate::engine::tests::ready() {
            return;
        }
        view.update(cx, |w, cx| w.open_paths(vec!["Cargo.toml".into()], cx));
        let now = until(&view, cx, "a refusal", |s| s.error.is_some());
        assert_eq!(now.cells, None);
        // The tab is empty again, and takes another file.
        assert!(view.read_with(cx, |w, cx| w.active().read(cx).is_blank()));
    }

    fn tabs(view: &Entity<Workspace>, cx: &mut VisualTestContext) -> (usize, usize) {
        view.read_with(cx, |w, _| (w.tabs.len(), w.active))
    }

    #[gpui::test]
    fn each_file_comes_back_as_it_was_left(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("left");
        std::fs::create_dir_all(&folder).unwrap();
        let (one, other) = (folder.join("one.h5ad"), folder.join("other.h5ad"));
        for path in [&one, &other] {
            std::fs::copy("samples/pbmc3k.h5ad", path).unwrap();
        }
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1280.), px(1100.)));
        view.update(cx, |w, cx| w.open_paths(vec![one.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        // A setting that is changed and not run, and two tabs.
        click(cx, "step-neighbours");
        click(cx, "neighbors-more");
        click(cx, "tab-0");
        click(cx, "view-scatter");
        let wide = until(&view, cx, "a plot", |s| {
            s.view == View::Scatter && s.picture.is_some()
        });
        // Its corner is dragged inwards.
        let corner = cx.debug_bounds("plot-corner").unwrap().center();
        let to = corner - gpui::point(px(60.), px(40.));
        cx.simulate_mouse_down(corner, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        let small = until(&view, cx, "a smaller plot", |s| s.picture != wide.picture);
        let size = |s: &Seen| {
            ["plot_width", "plot_height"].map(|k| s.tune[k].as_f64().unwrap_or_default())
        };
        let now = cx.debug_bounds("plot-corner").unwrap().center();
        assert!((now.x - to.x).abs() < px(2.) && (now.y - to.y).abs() < px(2.));
        assert!(size(&small)[0] > 160. && size(&small)[1] > 120.);
        // Another size of the window leaves it as it is.
        cx.simulate_resize(gpui::size(px(1400.), px(1100.)));
        let same = until(&view, cx, "the same plot", |_| true);
        assert_eq!(same.picture, small.picture);
        cx.simulate_keystrokes("secondary-t");
        click(cx, "view-highest");
        let left = until(&view, cx, "another plot", |s| s.view == View::Highest);
        assert_ne!(left.params, crate::data::Params::default());

        // Another file has tabs of its own, whatever is done to them.
        view.update(cx, |w, cx| w.open_paths(vec![other.clone()], cx));
        until(&view, cx, "the other file", |s| s.passing.is_some());
        while tabs(&view, cx).0 > 1 {
            click(cx, "tab-0");
            cx.simulate_keystrokes("secondary-w");
        }
        let theirs = seen(&view, cx);
        assert_eq!(theirs.params, crate::data::Params::default());

        view.update(cx, |w, cx| w.open_paths(vec![one.clone()], cx));
        let back = until(&view, cx, "the first file", |s| s.view == View::Highest);
        assert_eq!((tabs(&view, cx), back.params), ((2, 1), left.params));
        click(cx, "tab-0");
        let first = until(&view, cx, "its first tab", |s| s.view == View::Scatter);
        assert_eq!(size(&first), size(&small));
        view.update(cx, |w, cx| w.open_paths(vec![other.clone()], cx));
        until(&view, cx, "the other again", |s| s.passing.is_some());
        assert_eq!(tabs(&view, cx).0, 1);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_map_has_a_page_for_each_of_its_colours(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("pages");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("pages.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1000.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "tab-0");
        click(cx, "view-X_umap");
        until(&view, cx, "the map", |s| s.picture.is_some());
        let first = seen(&view, cx).by.unwrap();
        assert_eq!(seen(&view, cx).pages, std::slice::from_ref(&first));
        view.update(cx, |w, cx| {
            w.active().clone().update(cx, |v, cx| {
                v.color_by("CST3".into(), cx);
            })
        });
        until(&view, cx, "a second page", |s| s.pages.len() == 2);
        // Round both ways, by arrow, by key and by dot.
        for press in ["page-on", "right", "page-back", "left", "page-0", "page-1"] {
            let before = seen(&view, cx).by;
            match press {
                "left" | "right" => cx.simulate_keystrokes(press),
                _ => click(cx, press),
            }
            let after = seen(&view, cx);
            assert_ne!(after.by, before, "{press}");
            assert_eq!(after.pages, [first.clone(), "CST3".into()]);
        }
        click(cx, "page-drop");
        let left = seen(&view, cx);
        assert_eq!((left.by, left.pages), (Some(first.clone()), vec![first]));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_map_in_3d_is_turned_by_dragging_it(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("deep");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("deep.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1200.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "tab-0");
        click(cx, "view-X_pca");
        let flat = until(&view, cx, "the map", |s| {
            s.view == View::Embedding && s.picture.is_some()
        });
        click(cx, "over-depth");
        let deep = until(&view, cx, "the depth", |s| s.picture != flat.picture);
        assert_eq!(deep.tune, json!({"depth": true}));
        // To the right by 100 and down by 40, at half a degree for each.
        let middle = cx.debug_bounds("stage").unwrap().center();
        let to = middle + point(px(100.), px(40.));
        cx.simulate_mouse_down(middle, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        let turned = until(&view, cx, "another side", |s| s.picture != deep.picture);
        assert_eq!(
            turned.tune,
            json!({"depth": true, "turn": -110.0, "tilt": 40.0})
        );
        assert_eq!(turned.zoom, 1.);
        // A double-click goes back to how it was, and the switch to the flat map.
        cx.simulate_event(gpui::MouseDownEvent {
            button: MouseButton::Left,
            position: middle,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        until(&view, cx, "the first side", |s| s.picture == deep.picture);
        click(cx, "over-depth");
        until(&view, cx, "the flat map", |s| s.picture == flat.picture);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_plot_of_a_grid_can_have_its_own_colours(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("own");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("own.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1200.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "tab-0");
        click(cx, "view-sizes");
        until(&view, cx, "the first", |s| s.view == View::Sizes);
        cx.simulate_keystrokes("secondary-g");
        click(cx, "view-X_umap");
        until(&view, cx, "the grid", |s| s.view == View::Grid);
        // The palettes of the plots, in their order.
        let drawn = |s: &Seen| -> Vec<String> {
            let picture = s.picture.clone().unwrap_or_default();
            let from = picture.find('{').unwrap_or_default();
            let spec: serde_json::Value = serde_json::from_str(&picture[from..]).unwrap();
            let panels = spec["panels"].as_array().cloned().unwrap_or_default();
            let named = panels.iter().map(|p| p["palette"].as_str());
            named.map(|p| p.unwrap_or_default().to_string()).collect()
        };
        let (all, own) = ("cellestial", "d3:category10");
        let shows = |view: &_, cx: &mut VisualTestContext, wanted: [&str; 2]| {
            let now = until(view, cx, "the colours", |s| drawn(s) == wanted);
            assert_eq!(now.error, None);
        };
        shows(&view, cx, [all, all]);
        click(cx, "panel-1");
        click(cx, "palette");
        click(cx, "palette-d3:category10");
        shows(&view, cx, [all, own]);
        cx.update(|_, cx| assert_eq!(cx.global::<Settings>().palette, all));
        // It keeps them by itself, and where it is put back.
        cx.simulate_keystrokes("escape");
        click(cx, "change-panel");
        until(&view, cx, "the map alone", |s| {
            s.view == View::Embedding && s.picture.as_ref().is_some_and(|p| p.contains(own))
        });
        click(cx, "to-grid");
        until(&view, cx, "the grid again", |s| s.view == View::Grid);
        shows(&view, cx, [all, own]);
        // It is given back those of the others, and all are changed together.
        click(cx, "palette");
        click(cx, "palette-as-all");
        shows(&view, cx, [all, all]);
        click(cx, "palette-d3:category10");
        shows(&view, cx, [all, own]);
        cx.simulate_keystrokes("escape");
        click(cx, "whole-grid");
        click(cx, "palette");
        click(cx, "palette-d3:category10");
        shows(&view, cx, [own, own]);
        click(cx, "palette-cellestial");
        shows(&view, cx, [all, all]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn conditions_are_compared_and_what_is_compared_can_be_changed(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("conditions");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        // Four donors, two of each condition. By the lab one of them is alone.
        let made = std::process::Command::new(std::env::var("CELLVIEW_PYTHON").unwrap())
            .arg("-c")
            .arg(
                "import sys, anndata; d = anndata.read_h5ad('samples/pbmc3k.h5ad'); \
                 of = [i % 4 for i in range(d.n_obs)]; \
                 d.obs['donor'] = ['abcd'[i] for i in of]; \
                 d.obs['condition'] = ['ctrl' if i < 2 else 'stim' for i in of]; \
                 d.obs['lab'] = ['x' if i < 1 else 'y' for i in of]; d.write_h5ad(sys.argv[1])",
            )
            .arg(&data)
            .status();
        assert!(made.unwrap().success());
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1200.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 4);
        assert_eq!(seen(&view, cx).unanswered, []);
        click(cx, "downstream");
        click(cx, "ask-conditions");
        let first = until(&view, cx, "the comparison", |s| s.view == View::Conditions);
        assert_eq!(first.error, None);
        // Another group of cells is a page away.
        click(cx, "page-on");
        let next = until(&view, cx, "another group", |s| s.picture != first.picture);
        assert_eq!(next.error, None);
        // What cannot be compared says so, and the way back is still there.
        click(cx, "option-condition");
        click(cx, "choice-condition-1");
        let refused = until(&view, cx, "a refusal", |s| s.error.is_some());
        assert!(refused.error.unwrap().contains("two samples or more"));
        click(cx, "option-condition");
        click(cx, "choice-condition-0");
        let back = until(&view, cx, "it back", |s| s.picture.is_some());
        assert_eq!((back.error, back.picture), (None, next.picture));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn cells_are_selected_by_drawing_around_them(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("around");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("around.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1000.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "tab-0");
        click(cx, "view-X_umap");
        let map = until(&view, cx, "the map", |s| {
            s.view == View::Embedding && s.picture.is_some()
        });
        let around = |cx: &mut VisualTestContext| {
            let stage = cx.debug_bounds("stage").unwrap();
            // Out of the way of the pills under the plot.
            let (from, to) = (
                stage.origin + gpui::point(px(6.), px(30.)),
                stage.bottom_right(),
            );
            let to = to - gpui::point(px(6.), px(60.));
            cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
            for corner in [gpui::point(to.x, from.y), to, gpui::point(from.x, to.y)] {
                cx.simulate_mouse_move(corner, MouseButton::Left, Modifiers::none());
            }
            cx.simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
        };
        // Without the button a drag moves the map, as ever.
        around(cx);
        assert_eq!(seen(&view, cx).inside, None);
        click(cx, "pick-cells");
        around(cx);
        let all = until(&view, cx, "what they are", |s| s.inside.is_some());
        assert_eq!(all.inside, map.cells);
        cx.simulate_keystrokes("escape");
        assert_eq!(seen(&view, cx).inside, None);
        around(cx);
        until(&view, cx, "the card again", |s| s.inside.is_some());
        click(cx, "keep-cells");
        let kept = until(&view, cx, "the group", |s| s.groups == ["Group 1"]);
        assert_eq!(kept.by.as_deref(), Some("selection"));
        assert_eq!(
            (kept.grouping, kept.inside, kept.error),
            (kept.by, None, None)
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_plot_is_laid_out_with_others(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("layouts");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1200.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "analyse");
        until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        click(cx, "tab-0");
        click(cx, "view-X_umap");
        click(cx, "offer-0");
        let map = until(&view, cx, "two pages", |s| {
            s.view == View::Embedding && s.pages.len() == 2 && s.picture.is_some()
        });
        // One plot has nothing to keep the shape of, until it is split into panels itself.
        assert!(cx.debug_bounds("shape").is_none());
        let tab = view.read_with(cx, |w, _| w.active().clone());
        let split = |cx: &mut VisualTestContext, tune: Value| {
            let tune = tune.as_object().unwrap().clone();
            tab.update(cx, |tab, cx| tab.set_tune(tune, cx));
        };
        split(cx, json!({ "split": "leiden", "split_ncol": 4 }));
        let wide = until(&view, cx, "its panels", |s| s.picture != map.picture);
        let tall = |cx: &mut VisualTestContext| {
            let corner = cx.debug_bounds("plot-corner").unwrap().center();
            f32::from((corner - cx.debug_bounds("stage").unwrap().center()).y)
        };
        let all = tall(cx);
        click(cx, "shape");
        let kept = until(&view, cx, "their shape", |s| s.picture != wide.picture);
        assert_eq!(kept.tune["keep_shape"], json!(true));
        assert!(tall(cx) < all - 20., "{} {all}", tall(cx));
        click(cx, "shape");
        until(&view, cx, "all the room", |s| s.picture == wide.picture);
        split(cx, json!({}));
        until(&view, cx, "one map", |s| s.picture == map.picture);
        // The plot shown is the large one, and the rest is left to fill.
        click(cx, "layout");
        click(cx, "grid-large");
        let large = until(&view, cx, "the layout", |s| {
            s.view == View::Grid && s.picture.is_some() && s.picture != map.picture
        });
        assert_eq!((large.grid.len(), large.error), (3, None));
        assert_eq!(large.grid[1..], ["Empty", "Empty"]);
        assert_eq!(large.tune["ncol"], json!(3));
        // Each beside it is half as tall, one over the other.
        let above = cx.debug_bounds("cell-1").unwrap();
        let below = cx.debug_bounds("cell-2").unwrap();
        assert!(above.left() == below.left() && above.bottom() < below.top());
        click(cx, "cell-2");
        click(cx, "view-scatter");
        let two = until(&view, cx, "a plot", |s| s.grid[2] != "Empty");
        // In another layout the plots are the same, in their order, and none is lost to one
        // with fewer cells.
        for (to, count, columns) in [("grid-2x2", 4, 2), ("grid-2x1", 2, 1)] {
            let before = seen(&view, cx);
            click(cx, "layout");
            click(cx, to);
            let now = until(&view, cx, "another", |s| s.picture != before.picture);
            assert_eq!((now.grid.len(), now.error), (count, None));
            assert_eq!([&now.grid[0], &now.grid[1]], [&two.grid[0], &two.grid[2]]);
            assert_eq!(now.tune["ncol"], json!(columns));
        }
        // A press on a plot selects it, with a line around it, and one beside them none.
        let press = |at: gpui::Point<Pixels>, cx: &mut VisualTestContext| {
            cx.simulate_click(at, Modifiers::none());
            cx.run_until_parked();
        };
        let stage = cx.debug_bounds("stage").unwrap();
        assert_eq!(seen(&view, cx).panel, None);
        for (down, plot) in [(0.3, 0), (0.7, 1)] {
            let at = point(stage.center().x, stage.top() + stage.size.height * down);
            press(at, cx);
            assert_eq!(seen(&view, cx).panel, Some(plot));
            assert!(cx.debug_bounds("selected-plot").unwrap().contains(&at));
        }
        press(stage.origin + point(px(12.), stage.size.height / 2.), cx);
        assert_eq!(seen(&view, cx).panel, None);
        click(cx, "layout");
        click(cx, "grid-add");
        click(cx, "view-highest");
        until(&view, cx, "a third", |s| s.grid.len() == 3);
        click(cx, "layout");
        click(cx, "grid-1x2");
        let kept = until(&view, cx, "side by side", |s| s.tune["ncol"] == json!(2));
        assert_eq!(kept.grid.len(), 3);
        // Three in two columns take two rows, which leaves each the shape it has alone.
        let shape = |s: &Seen| s.tune["keep_shape"].clone();
        click(cx, "shape");
        assert_eq!(shape(&seen(&view, cx)), Value::Null);
        // In one column they are as narrow as it takes, and as wide again when that is undone.
        click(cx, "layout");
        click(cx, "grid-2x1");
        let flat = until(&view, cx, "over each other", |s| s.picture != kept.picture);
        let cell = |cx: &mut VisualTestContext| {
            let stage = cx.debug_bounds("stage").unwrap();
            cx.simulate_click(stage.center(), Modifiers::none());
            cx.run_until_parked();
            let one = cx.debug_bounds("selected-plot").unwrap().size;
            (f32::from(one.width), f32::from(one.height))
        };
        let wide = cell(cx);
        click(cx, "shape");
        let kept = until(&view, cx, "their shape", |s| s.picture != flat.picture);
        assert_eq!(shape(&kept), json!(true));
        let own = cell(cx);
        assert!((own.0 / wide.0 - 1. / 3.).abs() < 0.02, "{own:?} {wide:?}");
        assert!((own.1 - wide.1).abs() < 2., "{own:?} {wide:?}");
        click(cx, "shape");
        until(&view, cx, "all the room", |s| s.picture == flat.picture);
        click(cx, "layout");
        click(cx, "grid-1x2");
        until(&view, cx, "side by side", |s| s.tune["ncol"] == json!(2));

        // In a tab of its own, every page of a map at once.
        cx.simulate_keystrokes("secondary-t");
        click(cx, "view-X_umap");
        // It has the gene of the tab before, which can be the first that is offered.
        let one = until(&view, cx, "its first page", |s| s.pages.len() == 1);
        assert_ne!(one.by.as_deref(), Some("leiden"));
        view.update(cx, |w, cx| {
            let tab = w.active().clone();
            tab.update(cx, |tab, cx| tab.color_by("leiden".into(), cx))
        });
        let map = until(&view, cx, "its pages", |s| {
            s.view == View::Embedding && s.pages.len() == 2 && s.picture.is_some()
        });
        click(cx, "layout");
        click(cx, "grid-pages");
        let pages = until(&view, cx, "the pages", |s| {
            s.view == View::Grid && s.picture != map.picture
        });
        assert_eq!((pages.grid.len(), pages.error), (2, None));
        for (plot, page) in pages.grid.iter().zip(&map.pages) {
            assert!(plot.ends_with(page.as_str()), "{plot} is not of {page}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn a_tab_starts_from_an_empty_grid(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("cells");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1000.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        cx.simulate_keystrokes("secondary-t");
        click(cx, "grid-2x2");
        let empty = until(&view, cx, "the cells", |s| s.picture.is_some());
        assert_eq!((empty.grid.len(), empty.error), (4, None));
        let title = |cx: &mut VisualTestContext| {
            view.read_with(cx, |w, cx| w.active().read(cx).title(cx).to_string())
        };
        assert_eq!(title(cx), "Grid");
        // The one that is pressed is the one that is filled.
        let last = cx.debug_bounds("cell-3").unwrap();
        let first = cx.debug_bounds("cell-0").unwrap();
        assert!(last.left() > first.right() && last.top() > first.bottom());
        click(cx, "cell-3");
        click(cx, "view-scatter");
        let one = until(&view, cx, "a plot", |s| s.picture != empty.picture);
        assert_eq!((one.view, one.error), (View::Grid, None));
        assert!(one.grid[3].starts_with("Counts") && one.grid[0] == "Empty");
        assert_eq!(title(cx), "Grid of 1");
        // Without a cell in mind it is the first, and the rest stay where they are.
        cx.simulate_keystrokes("secondary-g");
        click(cx, "view-highest");
        let two = until(&view, cx, "another", |s| s.picture != one.picture);
        assert_eq!(two.grid.len(), 4);
        assert!(two.grid[0].starts_with("Highest") && two.grid[3] == one.grid[3]);
        // One that is taken out leaves its cell where it is, to be filled again.
        click(cx, "remove-0");
        let out = until(&view, cx, "it gone", |s| s.picture != two.picture);
        assert_eq!((&out.grid[0], &out.grid[3]), (&one.grid[0], &one.grid[3]));
        click(cx, "cell-0");
        click(cx, "view-highest");
        let back = until(&view, cx, "it back", |s| s.picture != out.picture);
        assert_eq!((back.grid, back.error), (two.grid, None));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_window_comes_back_only_where_it_can_be_reached() {
        let room = gpui::size(px(1440.), px(900.));
        let at = |x: f32, y: f32| json!({"x": x, "y": y, "width": 1180, "height": 760});
        let bounds = frame_within(&at(40., 30.), room).unwrap();
        assert_eq!((bounds.origin.x, bounds.size.width), (px(40.), px(1180.)));
        for gone in [
            at(1400., 30.),
            at(-900., 30.),
            at(40., 890.),
            json!({"x": 1}),
        ] {
            assert!(frame_within(&gone, room).is_none(), "{gone}");
        }
    }

    #[gpui::test]
    fn tabs_are_views_of_the_same_data(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1180.), px(1300.)));
        // Without data there is nothing for another tab to show.
        cx.simulate_keystrokes("secondary-t");
        assert_eq!(tabs(&view, cx), (0, 0));
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("tabs");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "tab-0");
        // The analysis comes first, where the plots begin however wide the panel is, and the
        // tabs follow it.
        let analysis = cx.debug_bounds("analysis").unwrap();
        assert_eq!(analysis.left(), px(theme::side_width()));
        assert!(cx.debug_bounds("tab-0").unwrap().left() > analysis.right());
        // All in one bar, the two panels' buttons each on the side of theirs.
        let at = |cx: &mut VisualTestContext, id| cx.debug_bounds(id).unwrap();
        assert!(at(cx, "panel-toggle").right() <= at(cx, "menu-open").left());
        assert!(at(cx, "menu-save").right() <= analysis.left());
        assert!(at(cx, "sidebar-toggle").left() > at(cx, "new-tab").right());

        // The analysis is there in every tab, one of which is closed over it.
        cx.simulate_keystrokes("secondary-t");
        assert_eq!(tabs(&view, cx), (2, 1));
        // It is empty, and asks for a plot.
        assert!(cx.debug_bounds("gallery").is_some());
        let second = until(&view, cx, "another view", |_| true);
        assert_eq!((second.cells, second.view), (Some(2700), View::Grid));
        click(cx, "analysis");
        click(cx, "step-neighbours");
        click(cx, "neighbors-more");
        let params = seen(&view, cx).params;
        cx.simulate_keystrokes("secondary-r");
        let other = view.read_with(cx, |w, cx| w.tabs[0].read(cx).activity());
        assert!(other.is_some());
        // The analysis itself is a part of the window, and stays.
        cx.simulate_keystrokes("secondary-w");
        assert_eq!(tabs(&view, cx), (2, 1));
        click(cx, "tab-1");
        cx.simulate_keystrokes("secondary-w");
        assert_eq!(tabs(&view, cx), (1, 0));
        let first = until(&view, cx, "the analysis", |s| s.groups.len() > 1);
        assert_eq!((first.params, first.error), (params, None));
        // It could show nothing but the quality of the cells before.
        assert_eq!(first.view, View::Embedding);

        // A new one starts from the look in front, and each keeps its own from there on.
        click(cx, "view-X_umap");
        cx.simulate_keystrokes("secondary-t");
        click(cx, "view-X_umap");
        let new = until(&view, cx, "a map", |_| true);
        assert_eq!(
            (new.view, new.by.as_deref()),
            (View::Embedding, Some("leiden"))
        );
        click(cx, "offer-0");
        click(cx, "view-violin");
        let violin = until(&view, cx, "violins", |s| s.view == View::Violin);
        cx.simulate_keystrokes("secondary-1");
        assert!(view.read_with(cx, |w, _| w.analysing));
        cx.simulate_keystrokes("secondary-2");
        let map = until(&view, cx, "the map", |_| true);
        assert_eq!((map.view, map.genes.len()), (View::Embedding, 0));
        // What was drawn in either is known in both.
        assert!(map.drawn.contains("violin"));
        cx.simulate_keystrokes("secondary-}");
        assert_eq!(
            until(&view, cx, "the violins", |_| true).picture,
            violin.picture
        );
        let name = view.read_with(cx, |w, cx| w.tabs[1].read(cx).title(cx));
        assert!(name.starts_with("Violin · "), "{name}");

        // Another file takes the place of this one for every tab, which keep their plots.
        let again = folder.join("again.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &again).unwrap();
        view.update(cx, |w, cx| w.open_paths(vec![again], cx));
        until(&view, cx, "the other file", |s| s.passing.is_some());
        assert!(view.read_with(cx, |w, _| w.analysing));
        click(cx, "tab-1");
        let now = until(&view, cx, "its plot", |_| true);
        assert_eq!((tabs(&view, cx), now.cells), ((2, 1), Some(2700)));
        assert_eq!((now.genes, now.error), (violin.genes, None));

        // With the last tab the analysis is left, and closing that closes the data.
        click(cx, "new-tab");
        assert_eq!(tabs(&view, cx), (3, 2));
        for left in [2, 1, 0] {
            cx.simulate_keystrokes("secondary-w");
            assert_eq!(tabs(&view, cx).0, left);
        }
        assert_eq!(seen(&view, cx).cells, Some(2700));
        cx.simulate_keystrokes("secondary-w");
        assert_eq!(seen(&view, cx).cells, None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_tabs_of_the_first_version_come_back() {
        let old = json!({ "active": 2, "tabs": [
            { "open": "a", "view": "violin" }, { "open": "b" }, { "open": "a", "view": "box" }]});
        let (origin, tabs, active) = last_session(&old).unwrap();
        assert_eq!((origin.as_str(), tabs.len(), active), ("a", 2, 1));
        assert_eq!(tabs[1]["view"], "box");
        let now = json!({ "open": "b", "active": 7, "tabs": [{ "view": "box" }, {}] });
        assert_eq!(last_session(&now).unwrap().2, 1);
        // All tabs were closed, and the analysis left.
        let bare = json!({ "open": "b", "active": 0, "tabs": [] });
        assert_eq!(last_session(&bare).unwrap(), ("b".into(), vec![], 0));
        for none in [
            json!({}),
            json!({ "tabs": [] }),
            json!({ "open": null, "tabs": [{}] }),
        ] {
            assert!(last_session(&none).is_none());
        }
    }

    #[gpui::test]
    fn plots_can_stay_white_in_a_dark_window(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("white");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(1400.), px(1000.)));
        view.update(cx, |w, cx| w.open_paths(vec![data], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        click(cx, "tab-0");
        click(cx, "view-scatter");
        let light = until(&view, cx, "a plot", |s| {
            s.view == View::Scatter && s.picture.is_some()
        });
        assert!(cx.debug_bounds("white-plots").is_none());
        click(cx, "theme");
        // The window waits for the plot, so at no time do they differ.
        let start = std::time::Instant::now();
        while !theme::dark() {
            cx.run_until_parked();
            assert!(view.read_with(cx, |w, cx| w.active().read(cx).is_in_colors()));
            assert!(start.elapsed() < Duration::from_secs(25));
            std::thread::sleep(Duration::from_millis(2));
        }
        let dark = until(&view, cx, "a dark one", |s| s.picture != light.picture);
        assert!(dark.picture.is_some());
        // The plot is as in a light window, and only the view of it is light.
        click(cx, "white-plots");
        until(&view, cx, "a white one", |s| s.picture == light.picture);
        assert!(theme::dark() && !theme::dark_page());
        assert!(!theme::on_page(theme::dark) && theme::dark());
        click(cx, "white-plots");
        until(&view, cx, "a dark one", |s| s.picture != light.picture);
        assert!(theme::dark_page());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[gpui::test]
    fn the_window_turns_dark_and_keeps_its_panel_without_data(cx: &mut TestAppContext) {
        let (_, cx) = open(cx);
        click(cx, "theme");
        assert!(theme::dark());
        cx.simulate_keystrokes("secondary-shift-d");
        assert!(!theme::dark());

        let beside = cx.debug_bounds("stage").unwrap();
        // A file is opened from the panel, so it stays while there is none.
        click(cx, "panel-toggle");
        assert!(!theme::panel());
        assert_eq!(cx.debug_bounds("stage").unwrap(), beside);
        assert!(cx.debug_bounds("path-field").is_some());
        cx.simulate_keystrokes("secondary-shift-l");
        assert!(theme::panel());
    }

    #[gpui::test]
    fn menus_open_and_close(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        click(cx, "menu-open");
        assert!(seen(&view, cx).menu);
        assert!(cx.debug_bounds("open-sample").is_some());
        // Its own title closes it, and does not open it again.
        click(cx, "menu-open");
        assert!(!seen(&view, cx).menu);
        click(cx, "menu-open");
        assert!(seen(&view, cx).menu);
        click(cx, "stage");
        assert!(!seen(&view, cx).menu);
        // One closed from elsewhere opens at the first press.
        click(cx, "menu-open");
        assert!(seen(&view, cx).menu);
    }

    #[gpui::test]
    fn the_tab_in_front_is_in_sight_among_many(cx: &mut TestAppContext) {
        if !crate::engine::tests::ready() {
            return;
        }
        let folder = settings::home().join("many");
        std::fs::create_dir_all(&folder).unwrap();
        let data = folder.join("cells.h5ad");
        std::fs::copy("samples/pbmc3k.h5ad", &data).unwrap();
        let (view, cx) = open(cx);
        cx.simulate_resize(gpui::size(px(800.), px(700.)));
        view.update(cx, |w, cx| w.open_paths(vec![data.clone()], cx));
        until(&view, cx, "the file", |s| s.passing.is_some());
        for _ in 0..14 {
            cx.simulate_keystrokes("secondary-t");
        }
        cx.run_until_parked();
        let last = cx.debug_bounds("tab-14").unwrap();
        let buttons = cx.debug_bounds("sidebar-toggle").unwrap();
        assert!(last.right() < buttons.left(), "{last:?} {buttons:?}");
        assert!(last.left() > px(theme::side_width()));
        assert!(buttons.right() < px(800.));
        cx.simulate_keystrokes("secondary-1");
        cx.run_until_parked();
        let analysis = cx.debug_bounds("analysis").unwrap();
        assert_eq!(analysis.left(), px(theme::side_width()));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Windows moves, sizes and closes the window itself, on the presses that are left
    /// to it.
    #[cfg(windows)]
    #[gpui::test]
    fn windows_gets_the_presses_on_its_title_bar(cx: &mut TestAppContext) {
        let (_, cx) = open(cx);
        for area in ["window-drag", "window-min", "window-max", "window-close"] {
            let there = cx.debug_bounds(area).expect(area).center();
            cx.simulate_mouse_move(there, None, Modifiers::none());
            cx.simulate_mouse_down(there, MouseButton::Left, Modifiers::none());
            let taken = cx.update(|window, _| window.default_prevented());
            assert!(!taken, "{area}");
        }
    }
}
