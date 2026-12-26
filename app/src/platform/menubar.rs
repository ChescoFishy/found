//! The menu bar, once gpui has built it. gpui only takes a whole new one for
//! every change, and macOS then fills that from scratch at the next key: it
//! asks another process for the Services, which can take tens of milliseconds.
//! So it is built once, and after that single items are changed where they are.
use super::*;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuItem,
};
use std::cell::RefCell;

thread_local! {
    static ITEMS: RefCell<Vec<Retained<NSMenuItem>>> = const { RefCell::new(vec![]) };
}
fn gather(menu: &NSMenu, found: &mut Vec<Retained<NSMenuItem>>) {
    for item in menu.itemArray() {
        if let Some(menu) = item.submenu() {
            gather(&menu, found)
        } else if item.action() == Some(sel!(handleGPUIMenuItem:)) {
            // macOS adds items of its own, which have other actions.
            found.push(item)
        }
    }
}
/// Remember the items gpui has just made, from first to last. How many.
pub fn adopt() -> usize {
    let bar = MainThreadMarker::new().and_then(|m| NSApplication::sharedApplication(m).mainMenu());
    let mut items = vec![];
    if let Some(bar) = bar {
        gather(&bar, &mut items)
    }
    ITEMS.replace(items.clone());
    items.len()
}
fn with(i: usize, change: impl FnOnce(&NSMenuItem)) {
    ITEMS.with_borrow(|all| {
        if let Some(item) = all.get(i) {
            change(item)
        }
    })
}
/// macOS dims what has no action, and asks nobody about it. It looks only when
/// a menu opens or a key is pressed; VoiceOver reads the other value until then.
pub fn enable(i: usize, on: bool) {
    with(i, |item| {
        // SAFETY: the selector gpui gave the item, which its delegate answers.
        unsafe { item.setAction(on.then_some(sel!(handleGPUIMenuItem:))) }
        item.setEnabled(on)
    })
}
pub fn check(i: usize, on: bool) {
    with(i, |item| {
        item.setState(if on {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        })
    })
}
pub fn rename(i: usize, title: &str) {
    with(i, |item| item.setTitle(&NSString::from_str(title)))
}
