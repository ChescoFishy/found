//! A non-activating drag source beside the Full Disk Access list.
use super::*;
use core_foundation::{
    array::CFArray,
    base::{CFType, TCFType},
    dictionary::CFDictionary,
    number::CFNumber,
    string::CFString,
};
use core_graphics::{display::CGDisplay, geometry::CGRect, window as cg};
use objc2_app_kit::{NSView, NSWorkspace};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::Duration;
use view::{col, row, symbol};

const WIDTH: f32 = 416.;
const HEIGHT: f32 = 82.;

struct Guide {
    icon: Option<platform::Picture>,
}

// Only read geometry. Window titles and screen contents aren't needed.
fn settings_frame() -> Option<Bounds<Pixels>> {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    if front.bundleIdentifier()?.to_string() != "com.apple.systempreferences" {
        return None;
    }
    let pid = front.processIdentifier();
    let list = cg::copy_window_info(cg::kCGWindowListOptionOnScreenOnly, 0)?;
    // SAFETY: CGWindowListCopyWindowInfo returns an array of string-keyed dictionaries.
    let windows: CFArray<CFDictionary<CFString, CFType>> =
        unsafe { CFArray::wrap_under_get_rule(list.as_concrete_TypeRef()) };
    let owner = CFString::new("kCGWindowOwnerPID");
    let bounds = CFString::new("kCGWindowBounds");
    windows.iter().find_map(|info| {
        if info.find(&owner)?.downcast::<CFNumber>()?.to_i32()? != pid {
            return None;
        }
        let rect =
            CGRect::from_dict_representation(&info.find(&bounds)?.downcast::<CFDictionary>()?)?;
        (rect.size.width >= 500. && rect.size.height >= 350.).then(|| {
            Bounds::new(
                point(px(rect.origin.x as f32), px(rect.origin.y as f32)),
                size(px(rect.size.width as f32), px(rect.size.height as f32)),
            )
        })
    })
}

fn placement(settings: Bounds<Pixels>, screen: Bounds<Pixels>) -> Point<Pixels> {
    let width = px(WIDTH);
    let x = settings.center().x - width / 2.;
    // Keep the guide attached to the lower edge, sliding just inside it
    // when there is no space below the window.
    point(
        x.clamp(screen.left(), (screen.right() - width).max(screen.left())),
        (settings.bottom() + px(6.)).min(screen.bottom() - px(HEIGHT)),
    )
}

fn position(cx: &App) -> Option<Point<Pixels>> {
    let frame = settings_frame()?;
    for display in cx.displays() {
        let origin = CGDisplay::new(u64::from(display.id()) as u32)
            .bounds()
            .origin;
        let mut bounds = display.visible_bounds();
        bounds.origin += point(px(origin.x as f32), px(origin.y as f32));
        if bounds.contains(&frame.center()) {
            return Some(placement(frame, bounds));
        }
    }
    None
}

fn move_to(w: &Window, p: Point<Pixels>, install: Option<&Path>) {
    let Ok(handle) = HasWindowHandle::window_handle(w) else {
        return;
    };
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return;
    };
    // SAFETY: the borrowed AppKit handle holds the NSView alive on the UI thread.
    let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
    if let Some(panel) = view.window() {
        if let Some(path) = install {
            panel.setHidesOnDeactivate(false);
            panel.setMovable(false);
            panel.setMovableByWindowBackground(false);
            platform::app_drag::install_app_drag(view, path);
        }
        let top = CGDisplay::main().bounds().size.height - f64::from(f32::from(p.y));
        panel.setFrameTopLeftPoint(objc2_foundation::NSPoint::new(f32::from(p.x) as f64, top));
    }
}

pub fn button_label() -> String {
    if platform::needs_privacy_step() {
        tr("Open Privacy & Security…")
    } else {
        tr("Open Full Disk Access…")
    }
}

pub fn open(cx: &mut App) {
    platform::full_access_settings();
    // Never offer a transient copy on a disk image or a development executable.
    let Ok(path) = update::bundle() else { return };
    cx.spawn(async move |cx| {
        for _ in 0..40 {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let Some(mut at) = cx.update(|cx| position(cx)) else {
                continue;
            };
            if cx.update(|cx| cx.global::<session::Windows>().access.is_some()) {
                return;
            }
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    at,
                    size(px(WIDTH), px(HEIGHT)),
                ))),
                kind: WindowKind::PopUp,
                focus: false,
                titlebar: None,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            };
            let opened = cx.update(|cx| {
                cx.open_window(options, move |w, cx| {
                    move_to(w, at, Some(&path));
                    cx.new(|_| Guide {
                        icon: platform::application_icon(48.),
                    })
                })
            });
            let Ok(handle) = opened.await else { return };
            cx.update(|cx| cx.global_mut::<session::Windows>().access = Some(handle.into()));
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let next = cx.update(|cx| position(cx));
                if next == Some(at)
                    && cx.update(|cx| cx.global::<session::Windows>().access.is_some())
                {
                    continue;
                }
                let Some(p) = next else {
                    handle.update(cx, |_, w, _| w.remove_window()).ok();
                    return;
                };
                if handle.update(cx, |_, w, _| move_to(w, p, None)).is_err() {
                    return;
                }
                at = p;
            }
        }
    })
    .detach();
}

impl Render for Guide {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = theme::look();
        let (prompt, detail) = if platform::needs_privacy_step() {
            (
                tr("Click Full Disk Access in Privacy & Security."),
                tr("Drag Found into the list or use +, then turn it on."),
            )
        } else {
            (
                tr("Drag Found into the Full Disk Access list."),
                tr("Already listed? Turn on the switch next to Found."),
            )
        };
        let source = row()
            .id("drag-found")
            .flex_1()
            .min_w_0()
            .h_full()
            .cursor(CursorStyle::OpenHand)
            .gap(px(10.))
            .aria_label(prompt.clone())
            .children(self.icon.as_ref().map(platform::Picture::show))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(13.))
                            .line_height(px(16.))
                            .child(prompt),
                    )
                    .child(
                        div()
                            .text_color(t.soft)
                            .text_size(px(12.))
                            .line_height(px(15.))
                            .child(detail),
                    ),
            );
        row()
            .size_full()
            .px(px(12.))
            .bg(t.panel)
            .text_color(t.ink)
            .child(source)
            .child(
                row()
                    .id("close-guide")
                    .role(Role::Button)
                    .aria_label(tr("Close"))
                    .size(px(24.))
                    .justify_center()
                    .rounded_full()
                    .hover(|s| s.bg(t.hover))
                    .child(symbol("xmark", 11., t.soft))
                    .on_click(|_, w, _| w.remove_window()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn guide_stays_centered_at_the_bottom_of_settings() {
        let screen = Bounds::new(point(px(0.), px(30.)), size(px(1440.), px(840.)));
        let mut settings = Bounds::new(point(px(100.), px(80.)), size(px(760.), px(620.)));
        let below = placement(settings, screen);
        assert_eq!(below.y, settings.bottom() + px(6.));
        assert_eq!(below.x + px(WIDTH / 2.), settings.center().x);
        settings.origin.y = px(240.);
        let inside = placement(settings, screen);
        assert_eq!(inside.x, below.x);
        assert_eq!(inside.y + px(HEIGHT), screen.bottom());
    }

    #[::core::prelude::v1::test]
    fn guide_stays_on_a_small_secondary_screen() {
        let screen = Bounds::new(point(px(-1024.), px(30.)), size(px(1024.), px(690.)));
        let settings = Bounds::new(point(px(-800.), px(30.)), size(px(800.), px(680.)));
        let p = placement(settings, screen);
        assert!(screen.contains(&p));
        assert!(p.x + px(WIDTH) <= screen.right());
        assert_eq!(p.y + px(HEIGHT), screen.bottom());
    }
}
