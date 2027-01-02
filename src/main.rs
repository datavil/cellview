//! cellview: single-cell analysis with Cytoplex and plots with Cellestial, in a window.

// A release build on Windows is a window, not a console program.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod data;
mod engine;
#[cfg(target_os = "linux")]
mod frame;
mod icons;
mod settings;
mod shapes;
mod theme;
mod ui;

use std::path::PathBuf;

use futures::StreamExt;
use gpui::{
    point, px, size, App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds,
    WindowOptions,
};

/// The part of the main screen the taskbar leaves free. GPUI gives the whole
/// screen, and centres a window behind the taskbar.
#[cfg(windows)]
fn beside_taskbar(cx: &App) -> Option<gpui::Size<gpui::Pixels>> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    let screen = cx.primary_display()?.bounds().size;
    // SAFETY: plain calls, and `info` says its own size as Windows asks.
    let info = unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let main = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if GetMonitorInfoW(main, &mut info) == 0 {
            return None;
        }
        info
    };
    // Windows counts in the screen's own pixels and GPUI in scaled ones, so
    // what is free is taken as a share of the whole.
    let (whole, free) = (info.rcMonitor, info.rcWork);
    let share = |free: i32, whole: i32| free as f32 / whole.max(1) as f32;
    Some(size(
        screen.width * share(free.right - free.left, whole.right - whole.left),
        screen.height * share(free.bottom - free.top, whole.bottom - whole.top),
    ))
}

/// A window of this size, or as much of it as fits, in the middle of the room.
/// Windows places a new window from the corner of the free part of the screen,
/// so the place is within that.
#[cfg(any(windows, test))]
fn fitted(
    window: gpui::Size<gpui::Pixels>,
    room: gpui::Size<gpui::Pixels>,
) -> Bounds<gpui::Pixels> {
    // For the frame Windows adds around it, and a little air.
    const AIR: f32 = 24.;
    let window = size(
        window.width.min(room.width - px(AIR)),
        window.height.min(room.height - px(AIR)),
    );
    let corner = point(
        (room.width - window.width) / 2.,
        (room.height - window.height) / 2.,
    );
    Bounds::new(corner, window)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version" || a == "-V") {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(
                windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
            );
        }
        println!("cellview {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let app = Application::new().with_assets(icons::Icons);
    // Files opened from Finder. Those the app was started for can come before it is ready, so
    // they wait here.
    let (hand, mut handed) = futures::channel::mpsc::unbounded();
    app.on_open_urls(move |urls| {
        let _ = hand.unbounded_send(paths_of(&urls));
    });
    app.run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        set_dock_icon();
        theme::add_fonts(cx);
        ui::input::bind_keys(cx);
        ui::workspace::bind_keys(cx);
        // Closing the last window quits.
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        // `cellview a.h5ad b.h5ad` opens each in a window of its own.
        let mut paths: Vec<PathBuf> = args.iter().map(PathBuf::from).collect();
        while let Ok(more) = handed.try_recv() {
            paths.extend(more);
        }
        let mut paths = paths.into_iter();
        open_window(paths.next(), true, cx);
        for path in paths {
            open_window(Some(path), false, cx);
        }
        cx.activate(true);
        cx.spawn(async move |cx| {
            while let Some(paths) = handed.next().await {
                let _ = cx.update(|cx| open_handed(paths, cx));
            }
        })
        .detach();
    });
}

/// The files meant by what the system hands over, such as `file:///a%20b.h5ad`.
fn paths_of(urls: &[String]) -> Vec<PathBuf> {
    let path = |url: &String| url::Url::parse(url).ok()?.to_file_path().ok();
    urls.iter().filter_map(path).collect()
}

/// Opens files from Finder: each in a window that has nothing open, or in one of its own.
pub fn open_handed(paths: Vec<PathBuf>, cx: &mut App) {
    for path in paths {
        if ui::dataset::bring_forward(&path.to_string_lossy(), None, cx) {
            continue;
        }
        let windows = cx.windows().into_iter();
        let free = windows
            .filter_map(|w| w.downcast::<ui::workspace::Workspace>())
            .find(|w| w.read(cx).is_ok_and(|w| w.is_free(cx)));
        match free {
            Some(window) => {
                let _ = window.update(cx, |this, window, cx| {
                    this.open_paths(vec![path], cx);
                    window.activate_window();
                });
            }
            None => open_window(Some(path), false, cx),
        }
    }
    cx.activate(true);
}

/// Opens a window, for the data at `path` or for whatever is chosen in it. The first one comes
/// back as it was at the next start.
pub fn open_window(path: Option<PathBuf>, first: bool, cx: &mut App) {
    // One that has the file already is all there is to show.
    let has = |path: &PathBuf| ui::dataset::bring_forward(&path.to_string_lossy(), None, cx);
    if path.as_ref().is_some_and(has) {
        return;
    }
    let window_size = size(px(1180.), px(760.));
    let bounds = Bounds::centered(None, window_size, cx);
    #[cfg(windows)]
    let bounds = beside_taskbar(cx).map_or(bounds, |room| fitted(window_size, room));
    // Beside the windows there are, not over them.
    let step = px(28. * (cx.windows().len() % 8) as f32);
    let bounds = Bounds::new(bounds.origin + point(step, step), bounds.size);
    // The first one goes where it was.
    let last = first.then(|| ui::workspace::last_frame(cx)).flatten();
    let (bounds, display) = match last {
        Some((bounds, display)) => (bounds, Some(display)),
        None => (WindowBounds::Windowed(bounds), None),
    };
    let options = WindowOptions {
        window_bounds: Some(bounds),
        display_id: display,
        window_min_size: Some(size(px(980.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some("cellview".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(15.))),
        }),
        // Linux asks the desktop for its own title bar; where it has none to give
        // (GNOME on Wayland), the title bar draws the window's buttons itself.
        #[cfg(target_os = "linux")]
        window_decorations: Some(frame::decorations()),
        app_id: Some("org.datavil.cellview".into()),
        focus: true,
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| ui::workspace::Workspace::new(first, window, cx));
        view.update(cx, |this, cx| {
            match path {
                Some(path) => this.open_paths(vec![path], cx),
                // With nothing named, what was open last time comes back.
                None if first => this.restore(window, cx),
                None => {}
            }
            #[cfg(debug_assertions)]
            if let Ok(what) = std::env::var("CELLVIEW_SHOW") {
                // Once the tabs have heard of the file.
                cx.defer_in(window, |this, window, cx| {
                    if [
                        "analysis-tab",
                        "cells",
                        "clusters",
                        "questions",
                        "methods",
                        "compare",
                        "code",
                        "notebook",
                        "plan",
                        "data",
                        "doublets",
                        "batch",
                        "flavor",
                        "trajectory",
                        "active",
                        "export",
                        "plot",
                    ]
                    .contains(&&*what)
                    {
                        this.analyse_in_front(window, cx);
                    }
                    this.active()
                        .update(cx, |tab, cx| tab.show_off(what, window, cx));
                });
            }
        });
        view
    })
    .expect("opening the window");
}

/// Puts the logo in the Dock. A bundled build gets it from Info.plist; this
/// covers `cargo run` and a bare binary.
#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../assets/icon.png"));
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_from_finder_are_told_by_their_urls() {
        let urls = ["file:///a/T%20cells%20%C3%A9.h5ad", "https://a.org/b.h5ad"];
        let paths = paths_of(&urls.map(String::from));
        assert_eq!(paths, [PathBuf::from("/a/T cells é.h5ad")]);
    }

    #[test]
    fn the_window_opens_clear_of_the_taskbar() {
        // A 1280 by 780 screen with a taskbar 48 high.
        let room = size(px(1280.), px(732.));
        let small = fitted(size(px(1180.), px(760.)), room);
        assert_eq!(small.size, size(px(1180.), px(708.)));
        assert_eq!(small.origin, point(px(50.), px(12.)));
        // Where there is room it keeps its size.
        let large = fitted(size(px(1180.), px(760.)), size(px(1920.), px(1032.)));
        assert_eq!(large.size, size(px(1180.), px(760.)));
        assert_eq!(large.origin, point(px(370.), px(136.)));
    }
}
