//! The card a plot is exported from: its format, size, resolution and background, beside a
//! picture of what will be written. The engine draws that as it draws the file.

use super::*;

/// What a plot is saved as: the name and the end of the file's name. A .gif is of plots that
/// move, and there are none here. The last is for who writes code, and is kept apart.
const FORMATS: [(&str, &str); 7] = [
    ("PNG", "plot.png"),
    ("JPEG", "plot.jpg"),
    ("TIFF", "plot.tiff"),
    ("SVG", "plot.svg"),
    ("PDF", "plot.pdf"),
    ("HTML", "plot.html"),
    ("ggrs", "plot.ggrs"),
];
/// What each format is good for.
fn says_format(name: &str) -> &'static str {
    match name {
        "PNG" => "Best for slides and the web",
        "JPEG" => "Smallest file",
        "TIFF" => "Asked for by many journals",
        "SVG" => "Editable in Illustrator or Inkscape",
        "PDF" => "Best for papers and print",
        "HTML" => "Interactive web page",
        _ => "Editable in Python",
    }
}
/// Dots to the inch, and what they are for.
const RESOLUTIONS: [(u32, &str); 5] = [
    (72, "72, draft"),
    (150, "150, screen"),
    (300, "300, print"),
    (600, "600, line art"),
    (1200, "1200, finest"),
];
const UNITS: [Unit; 4] = [
    Unit::Pixels,
    Unit::Millimetres,
    Unit::Centimetres,
    Unit::Inches,
];
/// How ggrust lays a plot out: so many of its pixels to the inch.
const LAID_OUT: f64 = 96.;
/// The least and the most of a side, in inches.
const SIDES: (f64, f64) = (0.5, 60.);
/// More pixels than this take gigabytes to draw.
const MOST_PIXELS: f64 = 150e6;
/// How large the picture in the card is at most, each way.
const PREVIEW: f32 = 380.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Unit {
    Pixels,
    Millimetres,
    Centimetres,
    Inches,
}

impl Unit {
    fn name(self) -> &'static str {
        match self {
            Unit::Pixels => "pixels",
            Unit::Millimetres => "mm",
            Unit::Centimetres => "cm",
            Unit::Inches => "inches",
        }
    }
}

/// A figure in the card that is typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Figure {
    Width,
    Height,
    Quality,
}

#[derive(Clone, Debug)]
pub(super) struct Choice {
    /// Its place in `FORMATS`.
    format: usize,
    /// In inches.
    width: f64,
    height: f64,
    unit: Unit,
    /// Whether one side follows the other.
    keep: bool,
    resolution: u32,
    quality: u32,
    transparent: bool,
    dark: bool,
    /// Whether what few need is shown.
    advanced: bool,
}

impl Choice {
    fn new(dark: bool) -> Self {
        Self {
            format: 0,
            width: 0.,
            height: 0.,
            unit: Unit::Pixels,
            keep: true,
            resolution: 300,
            quality: 95,
            transparent: false,
            dark,
            advanced: false,
        }
    }

    fn is(&self, name: &str) -> bool {
        FORMATS[self.format].0 == name
    }

    /// Whether it is made of pixels, and not of shapes.
    fn in_pixels(&self) -> bool {
        self.format < 3
    }

    fn can_be_clear(&self) -> bool {
        !self.is("JPEG") && !self.is("ggrs")
    }

    /// How many of the unit there are to an inch.
    fn to_the_inch(&self) -> f64 {
        match self.unit {
            Unit::Pixels if self.in_pixels() => f64::from(self.resolution),
            Unit::Pixels => LAID_OUT,
            Unit::Millimetres => 25.4,
            Unit::Centimetres => 2.54,
            Unit::Inches => 1.,
        }
    }

    pub fn show(&self, figure: Figure) -> String {
        let side = match figure {
            Figure::Width => self.width,
            Figure::Height => self.height,
            Figure::Quality => return self.quality.to_string(),
        };
        let digits = match self.unit {
            Unit::Pixels => 0,
            Unit::Millimetres => 1,
            Unit::Centimetres | Unit::Inches => 2,
        };
        format!("{:.digits$}", side * self.to_the_inch())
    }

    /// Takes what was typed. What is no number changes nothing.
    pub fn read(&mut self, figure: Figure, text: &str) {
        let Some(typed) = text.replace(',', ".").parse::<f64>().ok() else {
            return;
        };
        if !typed.is_finite() || typed <= 0. || text == self.show(figure) {
            return;
        }
        let side = typed / self.to_the_inch();
        let (one, other) = match figure {
            Figure::Width => (&mut self.width, &mut self.height),
            Figure::Height => (&mut self.height, &mut self.width),
            Figure::Quality => {
                self.quality = typed.clamp(1., 100.) as u32;
                return;
            }
        };
        let mut times = side.clamp(SIDES.0, SIDES.1) / *one;
        if self.keep {
            // Neither side goes past what is possible, or they would not keep their proportions.
            times = times
                .min(SIDES.1 / one.max(*other))
                .max(SIDES.0 / one.min(*other));
            *other *= times;
        }
        *one *= times;
    }

    /// How many pixels the file has: as wide as was asked for, and as high as the plot is then,
    /// which ggrust lays out in whole pixels of its own. As `save_plot` in the engine has it.
    fn pixels(&self) -> (f64, f64) {
        let laid = |inches: f64| (inches * LAID_OUT).round();
        let across = (self.width * f64::from(self.resolution)).round();
        let down = laid(self.height) * (across + 0.01) / laid(self.width);
        (across, down.floor())
    }

    fn too_large(&self) -> bool {
        let (across, down) = self.pixels();
        self.in_pixels() && across * down > MOST_PIXELS
    }

    fn to_engine(&self) -> Value {
        json!({
            "width": self.width,
            "height": self.height,
            "dpi": self.resolution,
            "quality": self.quality,
            "transparent": self.transparent && self.can_be_clear(),
        })
    }

    /// What there is to know of the file that is not seen in the picture.
    fn about(&self) -> String {
        let (across, down) = self.pixels();
        match FORMATS[self.format].0 {
            "SVG" => {
                "Shapes that stay sharp at any size, to edit in Illustrator or Inkscape.".into()
            }
            "PDF" => "Shapes that stay sharp at any size, on one page.".into(),
            "HTML" => {
                "A page for the browser, where marks say what they are under the pointer.".into()
            }
            "ggrs" => {
                "The plot itself, which ggload of ggrust opens again. It holds the data drawn."
                    .into()
            }
            _ => format!(
                "{} × {} pixels",
                thousands(across as usize),
                thousands(down as usize)
            ),
        }
    }
}

/// The card while it is open.
pub(super) struct Exporting {
    choice: Choice,
    /// What the picture was made of, and the picture.
    preview: Option<(String, Arc<RenderImage>)>,
    /// What could not be drawn, and why.
    refused: Option<(String, SharedString)>,
    drawing: Option<Task<()>>,
}

impl Viewer {
    /// Opens the card, unless it is there.
    pub fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
        if self.exporting.is_some() {
            return;
        }
        let ready = self.info.is_some() && self.busy.is_none() && !self.is_empty();
        if !ready || self.nothing_to_save(cx) {
            return;
        }
        let Some((width, height)) = self.picture.as_ref().map(|p| (p.width, p.height)) else {
            return;
        };
        self.finish_editing(cx);
        (self.hover, self.adding, self.listing) = (None, None, false);
        // As the last one was, but for the size, which is that of the plot in the window.
        let mut choice = self
            .exported
            .clone()
            .unwrap_or_else(|| Choice::new(theme::dark_page()));
        (choice.width, choice.height) = (f64::from(width) / LAID_OUT, f64::from(height) / LAID_OUT);
        self.exporting = Some(Exporting {
            choice,
            preview: None,
            refused: None,
            drawing: None,
        });
        window.focus(&self.focus);
    }

    /// Puts the plot on the clipboard as it is shown, sharp enough for print.
    pub fn copy_plot(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
        let ready = self.info.is_some() && self.busy.is_none() && !self.is_empty();
        if !ready || self.nothing_to_save(cx) {
            return;
        }
        let Some((width, height)) = self.picture.as_ref().map(|p| (p.width, p.height)) else {
            return;
        };
        let mut choice = Choice::new(theme::dark_page());
        (choice.width, choice.height) = (f64::from(width) / LAID_OUT, f64::from(height) / LAID_OUT);
        let longest = choice.width.max(choice.height) * f64::from(choice.resolution);
        let with = json!({
            "spec": self.export_spec(&choice, cx),
            "export": choice.to_engine(),
            "longest": longest.round(),
        });
        self.ask_soon("preview_export", with, cx, |this, answer, cx| {
            let bytes = match answer {
                Ok(value) => png_of(&value).map_err(|e| e.to_string()),
                Err(f) if f.stopped => return,
                Err(f) => Err(f.error),
            };
            match bytes {
                Ok(bytes) => {
                    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes);
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                    this.error = None;
                }
                Err(e) => this.error = Some(e.into()),
            }
            cx.notify();
        });
    }

    pub(super) fn stop_exporting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        self.forget_export();
        cx.notify();
    }

    /// Puts the card away, and keeps what was chosen for the next time.
    pub(super) fn forget_export(&mut self) {
        if matches!(self.editing, Some((Editing::Export(_), ..))) {
            self.editing = None;
        }
        if let Some(card) = self.exporting.take() {
            self.exported = Some(card.choice);
            self.stale.extend(card.preview.map(|(_, image)| image));
        }
    }

    pub(super) fn export_figure(&self, figure: Figure) -> String {
        let card = self.exporting.as_ref();
        card.map_or(String::new(), |e| e.choice.show(figure))
    }

    pub(super) fn read_export(&mut self, figure: Figure, text: &str) {
        if let Some(card) = &mut self.exporting {
            card.choice.read(figure, text);
        }
    }

    fn change_export(&mut self, change: impl FnOnce(&mut Choice), cx: &mut Context<Self>) {
        self.finish_editing(cx);
        if let Some(card) = &mut self.exporting {
            change(&mut card.choice);
        }
        cx.notify();
    }

    fn export_spec(&self, choice: &Choice, cx: &App) -> Value {
        let (width, height) = (choice.width * LAID_OUT, choice.height * LAID_OUT);
        let mut spec = self.spec(width as f32, height as f32, 1., cx);
        spec["dark"] = json!(choice.dark);
        spec
    }

    /// Asks for the picture as it should be now, one at a time.
    pub(super) fn keep_preview(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(card) = self.exporting.as_ref().filter(|c| c.drawing.is_none()) else {
            return;
        };
        let longest = (PREVIEW * window.scale_factor()).round();
        let mut looks = card.choice.to_engine();
        // These do not show, and no other picture is needed for them.
        looks["dpi"] = json!(0);
        looks["quality"] = json!(0);
        let spec = self.export_spec(&card.choice, cx);
        let with = json!({ "spec": spec, "export": looks, "longest": longest });
        let key = format!("{}{with}", self.revision);
        let done = card.preview.as_ref().is_some_and(|(k, _)| *k == key);
        if done || card.refused.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let task = self.ask("preview_export", with, cx, move |this, answer, cx| {
            let Some(card) = &mut this.exporting else {
                return;
            };
            match answer {
                Ok(value) => {
                    let drawing = cx
                        .background_executor()
                        .spawn(async move { painted_from(&value) });
                    card.drawing = Some(cx.spawn(async move |this, cx| {
                        let image = drawing.await;
                        let _ = this.update(cx, |this, cx| {
                            let Some(card) = &mut this.exporting else {
                                return;
                            };
                            card.drawing = None;
                            match image {
                                Ok(image) => {
                                    card.refused = None;
                                    let old = card.preview.replace((key, image));
                                    this.stale.extend(old.map(|(_, image)| image));
                                }
                                Err(e) => card.refused = Some((key, e.to_string().into())),
                            }
                            cx.notify();
                        });
                    }));
                }
                Err(f) => {
                    card.drawing = None;
                    card.refused = Some((key, f.error.into()));
                }
            }
            cx.notify();
        });
        if let Some(card) = &mut self.exporting {
            card.drawing = Some(task);
        }
    }

    /// Asks where to, and writes the file.
    pub(super) fn export_now(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let Some(choice) = self.exporting.as_ref().map(|e| e.choice.clone()) else {
            return;
        };
        if choice.too_large() {
            return;
        }
        let mut spec = self.export_spec(&choice, cx);
        self.save_as(FORMATS[choice.format].1, cx, move |this, path, cx| {
            this.forget_export();
            spec["path"] = json!(path.to_string_lossy());
            let with = json!({ "spec": spec, "export": choice.to_engine() });
            this.ask_soon("save_plot", with, cx, |this, r, _| this.saved(path, r));
            cx.notify();
        });
    }

    // -- the card --------------------------------------------------------------------

    pub(super) fn export_card(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let card = self.exporting.as_ref()?;
        let choice = &card.choice;
        let small = || div().text_size(px(10.5)).text_color(theme::muted());
        let title = |text: &str| div().pb(px(3.)).child(label(spaced(text)));
        let formats = FORMATS.iter().enumerate().map(|(i, (name, _))| {
            let id = format!("format-{}", name.to_lowercase());
            chip(
                SharedString::from(id.clone()),
                name.to_string(),
                i == choice.format,
            )
            .debug_selector(move || id)
            .tooltip(tip(says_format(name)))
            .on_click(cx.listener(move |this, _, _, cx| this.change_export(|c| c.format = i, cx)))
        });
        let mut formats: Vec<_> = formats.collect();
        let for_code = formats.pop();
        let advanced = div()
            .id("advanced")
            .debug_selector(|| "advanced".into())
            .flex()
            .items_center()
            .justify_between()
            .h(px(24.))
            .mt(px(6.))
            .text_size(px(11.))
            .text_color(theme::muted())
            .cursor_pointer()
            .hover(|s| s.text_color(theme::ink()))
            .child("Advanced")
            .child(if choice.advanced { "−" } else { "+" })
            .tooltip(tip(if choice.advanced {
                "Fewer settings"
            } else {
                "More settings"
            }))
            .on_click(
                cx.listener(|this, _, _, cx| this.change_export(|c| c.advanced = !c.advanced, cx)),
            );
        let resolution = choice.resolution;
        let names = RESOLUTIONS.map(|(_, name)| name.to_string()).to_vec();
        let resolution = setting_row("Resolution", "resolution-name", "300 for most journals")
            .child(self.small_menu(
                Dropdown::Resolution,
                "dots",
                format!("{resolution} dpi"),
                names,
                RESOLUTIONS.iter().position(|(dots, _)| *dots == resolution),
                cx,
                |this, i, cx| this.change_export(|c| c.resolution = RESOLUTIONS[i].0, cx),
            ));
        let units =
            setting_row("Measured in", "unit-name", "Size of the picture").child(self.small_menu(
                Dropdown::Unit,
                "unit",
                choice.unit.name().into(),
                UNITS.map(|u| u.name().to_string()).to_vec(),
                UNITS.iter().position(|u| *u == choice.unit),
                cx,
                |this, i, cx| this.change_export(|c| c.unit = UNITS[i], cx),
            ));
        let shades = ["Light", "Dark"].map(String::from).to_vec();
        let colours = setting_row("Colours", "shade-name", "Light or dark").child(self.small_menu(
            Dropdown::Shade,
            "shade",
            shades[usize::from(choice.dark)].clone(),
            shades,
            Some(usize::from(choice.dark)),
            cx,
            |this, i, cx| this.change_export(|c| c.dark = i == 1, cx),
        ));
        let switch = |id: &'static str, on: bool| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .cursor_pointer()
                .child(toggle(on))
        };
        let keep =
            setting_row(
                "Keep proportions",
                "keep-name",
                "Lock the width to the height",
            )
            .child(switch("keep", choice.keep).on_click(
                cx.listener(|this, _, _, cx| this.change_export(|c| c.keep = !c.keep, cx)),
            ));
        let clear =
            setting_row(
                "Transparent background",
                "clear-name",
                "No background colour",
            )
            .child(switch("clear", choice.transparent).on_click(cx.listener(
                |this, _, _, cx| this.change_export(|c| c.transparent = !c.transparent, cx),
            )));
        let quality = setting_row("Quality", "quality-name", "Lower for a smaller file")
            .child(self.export_field(Figure::Quality, "quality", choice, cx));
        let too_large = choice.too_large();
        let settings =
            div()
                .w(px(264.))
                .flex_none()
                .flex()
                .flex_col()
                .child(title("FORMAT"))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(3.))
                        .pt(px(2.))
                        .pb(px(10.))
                        .children(formats),
                )
                .child(title("SIZE"))
                .child(
                    setting_row("Width", "width-name", "Width of the plot")
                        .child(self.export_field(Figure::Width, "width", choice, cx)),
                )
                .child(
                    setting_row("Height", "height-name", "Height of the plot")
                        .child(self.export_field(Figure::Height, "height", choice, cx)),
                )
                .child(units)
                .child(keep)
                .when(choice.in_pixels(), |d| d.child(resolution))
                .child(div().h(px(8.)))
                .child(title("LOOK"))
                .child(colours)
                .when(choice.can_be_clear(), |d| d.child(clear))
                .when(choice.is("JPEG"), |d| d.child(quality))
                .child(advanced)
                .when(choice.advanced, |d| {
                    d.child(
                        setting_row("Plot file for ggrust", "ggrs-name", "Editable in Python")
                            .children(for_code),
                    )
                })
                .child(small().pt(px(8.)).child(choice.about()))
                .when(too_large, |d| {
                    d.child(small().text_color(theme::danger()).child(
                    "That is more than can be drawn. Choose a lower resolution or a smaller size.",
                ))
                })
                .child(div().flex_1().min_h(px(14.)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            secondary("export-cancel", "Cancel", "Close without saving").on_click(
                                cx.listener(|this, _, window, cx| this.stop_exporting(window, cx)),
                            ),
                        )
                        .child(
                            primary("export", "Export…", "Save the picture")
                                .when(too_large, |d| d.opacity(0.4))
                                .on_click(cx.listener(|this, _, _, cx| this.export_now(cx))),
                        ),
                );
        let sheet = div()
            .debug_selector(|| "exporting".into())
            .flex()
            .gap(px(18.))
            .p(px(16.))
            .rounded(px(11.))
            .bg(theme::surface())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, swallow)
            .on_mouse_down(MouseButton::Right, swallow)
            .child(self.export_preview(card))
            .child(settings);
        // What is behind waits, and a press on it puts the card away.
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.25))
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.stop_exporting(window, cx)
                    }),
                )
                .child(sheet),
        )
    }

    /// The plot as the file will have it.
    fn export_preview(&self, card: &Exporting) -> impl IntoElement {
        let choice = &card.choice;
        let fit = f64::from(PREVIEW) / choice.width.max(choice.height);
        let clear = choice.transparent && choice.can_be_clear();
        let image = card.preview.as_ref().map(|(_, image)| image.clone());
        let there = image.is_some();
        // Hidden is what no longer holds.
        let why = card.refused.as_ref().map(|(_, why)| why.clone());
        div()
            .relative()
            .flex_none()
            .size(px(PREVIEW + 24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .bg(theme::sunken())
            .child(match why {
                Some(why) => div()
                    .p(px(20.))
                    .text_size(px(11.))
                    .text_color(theme::danger())
                    .child(why)
                    .into_any_element(),
                None => div()
                    .w(px((choice.width * fit) as f32))
                    .h(px((choice.height * fit) as f32))
                    .when(there, |d| d.shadow_sm())
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |place, _, window, _| {
                                let Some(image) = image else { return };
                                if clear {
                                    checked(place, window);
                                }
                                let _ = window.paint_image(place, px(0.).into(), image, 0, false);
                            },
                        )
                        .size_full(),
                    )
                    .into_any_element(),
            })
            .when(!there && card.refused.is_none(), |d| {
                d.child(div().absolute().child(label("drawing…")))
            })
    }

    /// A figure to press and type over.
    fn export_field(
        &self,
        figure: Figure,
        id: &'static str,
        choice: &Choice,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let field = match &self.editing {
            Some((Editing::Export(f), field, _)) if *f == figure => Some(field.clone()),
            _ => None,
        };
        let shape = div()
            .w(px(64.))
            .px(px(5.))
            .py(px(1.))
            .rounded(px(4.))
            .border_1()
            .font_family(theme::MONO)
            .text_size(px(10.5))
            .text_color(theme::ink());
        match field {
            Some(field) => shape
                .bg(theme::surface())
                .border_color(theme::border_focus())
                .child(field)
                .into_any_element(),
            None => shape
                .id(id)
                .debug_selector(move || format!("export-{id}"))
                .border_color(theme::border())
                .cursor_text()
                .hover(|s| s.bg(theme::sunken()))
                .child(choice.show(figure))
                .tooltip(tip("Type a size"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.finish_editing(cx);
                    this.edit(Editing::Export(figure), window, cx)
                }))
                .into_any_element(),
        }
    }
}

/// The squares that stand for nothing behind a picture.
fn checked(place: Bounds<Pixels>, window: &mut Window) {
    const SQUARE: f32 = 8.;
    window.paint_quad(gpui::fill(place, gpui::white()));
    let grey = gpui::rgb(0xdcdcdc);
    let across = (f32::from(place.size.width) / SQUARE).ceil() as usize;
    let down = (f32::from(place.size.height) / SQUARE).ceil() as usize;
    for (i, j) in (0..down).flat_map(|j| (0..across).map(move |i| (i, j))) {
        if (i + j) % 2 == 0 {
            continue;
        }
        let at = place.origin + point(px(i as f32 * SQUARE), px(j as f32 * SQUARE));
        let square = Bounds::new(at, size(px(SQUARE), px(SQUARE)));
        window.paint_quad(gpui::fill(square.intersect(&place), grey));
    }
}

/// The file the engine drew.
fn png_of(value: &Value) -> anyhow::Result<Vec<u8>> {
    use base64::Engine as _;
    let text = value["png"].as_str().unwrap_or_default();
    Ok(base64::engine::general_purpose::STANDARD.decode(text)?)
}

fn painted_from(value: &Value) -> anyhow::Result<Arc<RenderImage>> {
    let bytes = png_of(value)?;
    let mut image = image::load_from_memory(&bytes)?.into_rgba8();
    // gpui paints blue first.
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let image = RenderImage::new(smallvec::smallvec![image::Frame::new(image)]);
    Ok(Arc::new(image))
}

#[cfg(test)]
impl Exporting {
    /// The format, the pixels, and whether what is shown is of these settings.
    pub fn seen(&self) -> (&'static str, (f64, f64), bool) {
        let shown = self.preview.is_some() && self.drawing.is_none();
        (FORMATS[self.choice.format].0, self.choice.pixels(), shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_read_in_its_unit() {
        let mut c = Choice::new(false);
        (c.width, c.height) = (9., 6.);
        assert_eq!(c.show(Figure::Width), "2700");
        c.unit = Unit::Millimetres;
        c.read(Figure::Width, "85");
        assert_eq!(
            (c.show(Figure::Width), c.show(Figure::Height)),
            ("85.0".into(), "56.7".into())
        );
        // What the engine writes of 85 by 56.7 mm at 300 dots to the inch.
        assert_eq!(c.pixels(), (1004., 669.));
        c.keep = false;
        c.read(Figure::Height, "120,5");
        assert_eq!(
            (c.show(Figure::Width), c.show(Figure::Height)),
            ("85.0".into(), "120.5".into())
        );
        for nothing in ["", "wide", "-3", "0", "NaN"] {
            c.read(Figure::Height, nothing);
            assert_eq!(c.show(Figure::Height), "120.5");
        }
        // Shapes have no dots, so their pixels are those of a screen.
        (c.unit, c.format) = (Unit::Pixels, 3);
        c.read(Figure::Width, "960");
        assert_eq!(c.width, 10.);
        // Both sides stay within what can be drawn, and keep their proportions.
        (c.keep, c.width, c.height) = (true, 10., 5.);
        c.read(Figure::Height, "99999");
        assert_eq!((c.width, c.height), (60., 30.));
        c.read(Figure::Quality, "400");
        assert_eq!(c.quality, 100);
    }
}
