//! The palette.
//!
//! Paper white, ink black, one weight of hairline; or, dark, the same turned
//! over. The only saturated colours in the app are the data's, and those that tell the
//! words of code apart.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use gpui::Hsla;

/// Whether the window is drawn dark. One switch for the whole app, read by
/// every colour below and by the plots. Light unless asked,
/// whatever the system is set to.
#[cfg(not(test))]
static DARK: AtomicBool = AtomicBool::new(false);

// Tests run side by side, and one that turns the window dark must not tint
// another's plots halfway through: each test thread keeps its own switch.
#[cfg(test)]
thread_local! {
    static DARK: AtomicBool = const { AtomicBool::new(false) };
}

#[cfg(not(test))]
fn dark_window() -> bool {
    DARK.load(Ordering::Relaxed)
}

#[cfg(not(test))]
pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

#[cfg(test)]
fn dark_window() -> bool {
    DARK.with(|d| d.load(Ordering::Relaxed))
}

#[cfg(test)]
pub fn set_dark(dark: bool) {
    DARK.with(|d| d.store(dark, Ordering::Relaxed));
}

// Only what draws the window asks, which is one thread.
thread_local! {
    static WHITE_PLOTS: Cell<bool> = const { Cell::new(false) };
    static ON_PAGE: Cell<bool> = const { Cell::new(false) };
    static COMING: Cell<Option<(bool, bool)>> = const { Cell::new(None) };
}

/// Whether what is being coloured is dark: the window, or the view of the plots in `on_page`.
pub fn dark() -> bool {
    dark_window() && !(ON_PAGE.get() && white_plots())
}

/// Whether the view of the plots stays white in a dark window.
pub fn white_plots() -> bool {
    WHITE_PLOTS.get()
}

pub fn set_white_plots(white: bool) {
    WHITE_PLOTS.set(white);
}

/// Whether the plots are dark.
pub fn dark_page() -> bool {
    on_page(dark)
}

/// The colours to come, as a dark window and white plots. The window keeps those it has until
/// `turn`, so that it changes together with the plot, which takes the engine a moment to draw.
pub fn turn_to(dark: bool, white_plots: bool) {
    COMING.set(Some((dark, white_plots)));
}

/// Those to come, or those there are.
pub fn coming() -> (bool, bool) {
    COMING.get().unwrap_or((dark_window(), white_plots()))
}

/// Whether plots are to be drawn dark from now on.
pub fn draws_dark() -> bool {
    let (dark, white_plots) = coming();
    dark && !white_plots
}

pub fn turn() {
    let (dark, white_plots) = coming();
    set_dark(dark);
    set_white_plots(white_plots);
    COMING.set(None);
}

/// Builds what is in the view of the plots, in the colours that go with its page. What is painted
/// later has to take its colours along.
pub fn on_page<T>(build: impl FnOnce() -> T) -> T {
    let before = ON_PAGE.replace(true);
    let built = build();
    ON_PAGE.set(before);
    built
}

/// Whether the panel at the left of the view is shown. A layout rather than a colour, but
/// switched and kept the same way as the page.
#[cfg(not(test))]
static PANEL: AtomicBool = AtomicBool::new(true);

#[cfg(test)]
thread_local! {
    static PANEL: AtomicBool = const { AtomicBool::new(true) };
}

#[cfg(not(test))]
pub fn panel() -> bool {
    PANEL.load(Ordering::Relaxed)
}

#[cfg(not(test))]
pub fn set_panel(shown: bool) {
    PANEL.store(shown, Ordering::Relaxed);
}

#[cfg(test)]
pub fn panel() -> bool {
    PANEL.with(|d| d.load(Ordering::Relaxed))
}

#[cfg(test)]
pub fn set_panel(shown: bool) {
    PANEL.with(|d| d.store(shown, Ordering::Relaxed));
}

/// Whether the panel that adjusts the plot is shown at the right of the view.
#[cfg(not(test))]
static SIDEBAR: AtomicBool = AtomicBool::new(true);

#[cfg(test)]
thread_local! {
    static SIDEBAR: AtomicBool = const { AtomicBool::new(true) };
}

#[cfg(not(test))]
pub fn sidebar() -> bool {
    SIDEBAR.load(Ordering::Relaxed)
}

#[cfg(not(test))]
pub fn set_sidebar(shown: bool) {
    SIDEBAR.store(shown, Ordering::Relaxed);
}

#[cfg(test)]
pub fn sidebar() -> bool {
    SIDEBAR.with(|d| d.load(Ordering::Relaxed))
}

#[cfg(test)]
pub fn set_sidebar(shown: bool) {
    SIDEBAR.with(|d| d.store(shown, Ordering::Relaxed));
}

/// How wide the panel is, as dragged by the divider. Shared by every tab.
pub const SIDE_WIDTH: f32 = 320.0;
#[cfg(not(test))]
static SIDE: AtomicU32 = AtomicU32::new(SIDE_WIDTH.to_bits());

#[cfg(test)]
thread_local! {
    static SIDE: AtomicU32 = const { AtomicU32::new(SIDE_WIDTH.to_bits()) };
}

#[cfg(not(test))]
pub fn side_width() -> f32 {
    f32::from_bits(SIDE.load(Ordering::Relaxed))
}

#[cfg(not(test))]
fn store_side(bits: u32) {
    SIDE.store(bits, Ordering::Relaxed);
}

#[cfg(test)]
pub fn side_width() -> f32 {
    SIDE.with(|d| f32::from_bits(d.load(Ordering::Relaxed)))
}

#[cfg(test)]
fn store_side(bits: u32) {
    SIDE.with(|d| d.store(bits, Ordering::Relaxed));
}

pub fn set_side_width(w: f32) {
    store_side(w.clamp(SIDE_WIDTH, 640.0).to_bits());
}

const fn hsla(h: f32, s: f32, l: f32, a: f32) -> Hsla {
    Hsla { h, s, l, a }
}

/// Each colour as a light and a dark pair. The dark side is the same warm
/// grey turned over: charcoal paper, chalk ink.
macro_rules! palette {
    ($($(#[$doc:meta])* $name:ident: $light:expr, $dark:expr;)*) => {
        $(
            $(#[$doc])*
            pub fn $name() -> Hsla {
                if dark() { $dark } else { $light }
            }
        )*
    };
}

palette! {
    /// Window background.
    paper: hsla(0.1250, 0.3333, 0.9765, 1.00), hsla(0.1111, 0.0600, 0.0950, 1.00);

    /// Cards and panels.
    surface: hsla(0.0000, 0.0000, 1.0000, 1.00), hsla(0.1111, 0.0500, 0.1250, 1.00);

    /// Input wells and inactive chips.
    sunken: hsla(0.1333, 0.1852, 0.9471, 1.00), hsla(0.1111, 0.0600, 0.0700, 1.00);

    /// The bar with the tabs, further back than what is open under it.
    bar: hsla(0.1200, 0.1500, 0.9100, 1.00), hsla(0.1111, 0.0600, 0.0450, 1.00);

    /// A tab that is not open: never lighter than the one that is.
    tab_behind: hsla(0.1111, 0.1579, 0.8882, 1.00), hsla(0.1111, 0.0600, 0.0800, 1.00);

    /// Hairlines.
    border: hsla(0.1111, 0.1579, 0.8882, 1.00), hsla(0.1111, 0.0500, 0.2050, 1.00);

    /// Focused field outline.
    border_focus: hsla(0.6667, 0.0833, 0.0941, 1.00), hsla(0.1111, 0.1500, 0.9200, 1.00);

    /// Primary text, and the fill of primary buttons.
    ink: hsla(0.6667, 0.0833, 0.0941, 1.00), hsla(0.1111, 0.1500, 0.9200, 1.00);

    /// Body text.
    text: hsla(0.6667, 0.0617, 0.1588, 1.00), hsla(0.1111, 0.0800, 0.8300, 1.00);

    /// Secondary text.
    muted: hsla(0.1061, 0.0435, 0.5039, 1.00), hsla(0.1061, 0.0435, 0.5800, 1.00);

    /// Placeholders and disabled text.
    faint: hsla(0.1111, 0.0750, 0.6863, 1.00), hsla(0.1111, 0.0500, 0.4200, 1.00);

    /// Strings in code.
    code_text: hsla(0.4000, 0.4500, 0.3200, 1.00), hsla(0.3700, 0.3200, 0.6300, 1.00);

    /// Numbers in code.
    code_number: hsla(0.0600, 0.7000, 0.4100, 1.00), hsla(0.0800, 0.6500, 0.6600, 1.00);

    /// Python's own words.
    code_keyword: hsla(0.9100, 0.5000, 0.4300, 1.00), hsla(0.9100, 0.5000, 0.7200, 1.00);

    /// What is called in code.
    code_call: hsla(0.6000, 0.6000, 0.4300, 1.00), hsla(0.5800, 0.6000, 0.7200, 1.00);

    /// The names of arguments.
    code_argument: hsla(0.7500, 0.2500, 0.4700, 1.00), hsla(0.7400, 0.3000, 0.7500, 1.00);

    /// Text caret.
    caret: hsla(0.6667, 0.0833, 0.0941, 1.00), hsla(0.1111, 0.1500, 0.9200, 1.00);

    /// Text selection.
    selection: hsla(0.6667, 0.0833, 0.0941, 0.14), hsla(0.1111, 0.1500, 0.9200, 0.20);

    /// Errors.
    danger: hsla(0.0092, 0.7005, 0.4059, 1.00), hsla(0.0092, 0.7500, 0.6200, 1.00);

    /// Text on an ink-filled surface.
    on_ink: hsla(0.1250, 0.3333, 0.9765, 1.00), hsla(0.1111, 0.0600, 0.0950, 1.00);
}

/// The page behind the plots: the colour the engine draws them on.
pub fn page() -> Hsla {
    if dark_page() {
        gpui::rgb(0x1c1c1b).into()
    } else {
        gpui::rgb(0xffffff).into()
    }
}

/// Monospace family, used for genes, identifiers and figures: one that ships
/// with each system.
#[cfg(target_os = "macos")]
pub const MONO: &str = "Menlo";
#[cfg(windows)]
pub const MONO: &str = "Consolas";
#[cfg(not(any(target_os = "macos", windows)))]
pub const MONO: &str = "DejaVu Sans Mono";

/// The text of the window: the system's own font, except on Linux, where it may not be
/// one GPUI finds.
#[cfg(target_os = "linux")]
pub const SANS: &str = "Inter";
#[cfg(not(target_os = "linux"))]
pub const SANS: &str = ".SystemUIFont";

/// Rounded sans for the wordmark at the head of the panel: Quicksand Bold,
/// shipped inside the app so it is the same on every system.
pub const ROUNDED: &str = "Quicksand";

/// Registers the fonts the app carries, before any window draws. Linux may have
/// none that GPUI finds by name, and it stops without one, so Inter goes along.
pub fn add_fonts(cx: &mut gpui::App) {
    let fonts: Vec<std::borrow::Cow<'static, [u8]>> = vec![
        include_bytes!("../assets/fonts/Quicksand-Bold.ttf")
            .as_slice()
            .into(),
        #[cfg(target_os = "linux")]
        include_bytes!("../assets/fonts/Inter-Regular.ttf")
            .as_slice()
            .into(),
    ];
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("cellview: couldn't load the display font: {e}");
    }
}

/// A shortcut as this system writes it: `⇧⌘T` on a Mac, `Ctrl+Shift+T`
/// elsewhere. Written the Mac way, with ⇧ before ⌘.
pub fn keys(mac: &str) -> String {
    if cfg!(target_os = "macos") {
        mac.to_string()
    } else {
        spelled_out(mac)
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn spelled_out(mac: &str) -> String {
    let mut parts = Vec::new();
    let mut rest = mac;
    for (glyph, name) in [("⌃", "Ctrl"), ("⌥", "Alt"), ("⇧", "Shift"), ("⌘", "Ctrl")] {
        if let Some(r) = rest.strip_prefix(glyph) {
            parts.push(name);
            rest = r;
        }
    }
    // ⌘ comes last on a Mac but Ctrl comes first elsewhere.
    if parts.last() == Some(&"Ctrl") && parts.len() > 1 {
        parts.pop();
        parts.insert(0, "Ctrl");
    }
    parts.push(rest);
    parts.join("+")
}

#[cfg(test)]
mod tests {
    #[test]
    fn shortcuts_are_spelled_out_off_a_mac() {
        assert_eq!(super::spelled_out("⌘T"), "Ctrl+T");
        assert_eq!(super::spelled_out("⇧⌘T"), "Ctrl+Shift+T");
        assert_eq!(super::spelled_out("⌘O"), "Ctrl+O");
    }
}
