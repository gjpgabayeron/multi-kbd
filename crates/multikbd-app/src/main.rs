//! T010 spike: prove a pinned GPUI window creates, minimises, and
//! closes on Windows. Verified 2026-12-25 by an automated lifecycle
//! check (launch, minimise/restore via Win32, close — clean exit 0).
//! Manual check: launch, minimise to taskbar, restore, close.

use gpui::{
    App, AppContext, Bounds, Context, IntoElement, ParentElement, Render, SharedString, Styled,
    TaskExt, Window, WindowBounds, WindowOptions, div, px, size,
};
use gpui_platform::application;

struct HelloWorld {
    text: SharedString,
}

impl Render for HelloWorld {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .bg(gpui::rgb(0x505050))
            .text_xl()
            .text_color(gpui::rgb(0xffffff))
            .child(format!("MultiKbd spike — hello, {}!", self.text))
    }
}

fn main() {
    // Pinned-GPUI idiom (crates.io hello_world example; version pin in
    // this crate's Cargo.toml): the platform application comes from
    // the companion `gpui_platform` crate.
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(640.0), px(400.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("MultiKbd — GPUI spike (T010)".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.open_window(options, |_, cx| {
            cx.new(|_| HelloWorld {
                text: "Windows".into(),
            })
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
