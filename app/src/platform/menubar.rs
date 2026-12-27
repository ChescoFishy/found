//! The menu bar, once gpui has built it. gpui only takes a whole new one for
//! every change, and macOS then fills that from scratch at the next key: it
//! asks another process for the Services, which can take tens of milliseconds.
//! So it is built once, and after that single items are changed where they are.
use super::*;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSDownArrowFunctionKey,
    NSEndFunctionKey, NSEventModifierFlags, NSF1FunctionKey, NSF2FunctionKey, NSF3FunctionKey,
    NSF4FunctionKey, NSF5FunctionKey, NSF6FunctionKey, NSF7FunctionKey, NSF8FunctionKey,
    NSF9FunctionKey, NSF10FunctionKey, NSF11FunctionKey, NSF12FunctionKey, NSF13FunctionKey,
    NSF14FunctionKey, NSF15FunctionKey, NSF16FunctionKey, NSF17FunctionKey, NSF18FunctionKey,
    NSF19FunctionKey, NSF20FunctionKey, NSF21FunctionKey, NSF22FunctionKey, NSF23FunctionKey,
    NSF24FunctionKey, NSF25FunctionKey, NSF26FunctionKey, NSF27FunctionKey, NSF28FunctionKey,
    NSF29FunctionKey, NSF30FunctionKey, NSF31FunctionKey, NSF32FunctionKey, NSF33FunctionKey,
    NSF34FunctionKey, NSF35FunctionKey, NSHelpFunctionKey, NSHomeFunctionKey,
    NSLeftArrowFunctionKey, NSMenu, NSMenuItem, NSPageDownFunctionKey, NSPageUpFunctionKey,
    NSRightArrowFunctionKey, NSUpArrowFunctionKey,
};
use std::borrow::Cow;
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
/// Put a heading over an item.
pub fn head(i: usize, title: &str) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    with(i, |item| {
        // SAFETY: the menu an item is in; it is only asked for its place.
        let Some(menu) = (unsafe { item.menu() }) else {
            return;
        };
        let at = menu.indexOfItem(item);
        if at >= 0 {
            let title = NSString::from_str(title);
            menu.insertItem_atIndex(&NSMenuItem::sectionHeaderWithTitle(&title, main), at)
        }
    })
}
fn menu_equivalent(key: &str) -> Cow<'_, str> {
    let code = match key {
        "space" => b' ' as u32,
        "backspace" => 0x08,
        "delete" => 0x7f,
        "escape" => 0x1b,
        "tab" => b'\t' as u32,
        "enter" => b'\r' as u32,
        "up" => NSUpArrowFunctionKey,
        "down" => NSDownArrowFunctionKey,
        "left" => NSLeftArrowFunctionKey,
        "right" => NSRightArrowFunctionKey,
        "pageup" => NSPageUpFunctionKey,
        "pagedown" => NSPageDownFunctionKey,
        "home" => NSHomeFunctionKey,
        "end" => NSEndFunctionKey,
        "insert" => NSHelpFunctionKey,
        "f1" => NSF1FunctionKey,
        "f2" => NSF2FunctionKey,
        "f3" => NSF3FunctionKey,
        "f4" => NSF4FunctionKey,
        "f5" => NSF5FunctionKey,
        "f6" => NSF6FunctionKey,
        "f7" => NSF7FunctionKey,
        "f8" => NSF8FunctionKey,
        "f9" => NSF9FunctionKey,
        "f10" => NSF10FunctionKey,
        "f11" => NSF11FunctionKey,
        "f12" => NSF12FunctionKey,
        "f13" => NSF13FunctionKey,
        "f14" => NSF14FunctionKey,
        "f15" => NSF15FunctionKey,
        "f16" => NSF16FunctionKey,
        "f17" => NSF17FunctionKey,
        "f18" => NSF18FunctionKey,
        "f19" => NSF19FunctionKey,
        "f20" => NSF20FunctionKey,
        "f21" => NSF21FunctionKey,
        "f22" => NSF22FunctionKey,
        "f23" => NSF23FunctionKey,
        "f24" => NSF24FunctionKey,
        "f25" => NSF25FunctionKey,
        "f26" => NSF26FunctionKey,
        "f27" => NSF27FunctionKey,
        "f28" => NSF28FunctionKey,
        "f29" => NSF29FunctionKey,
        "f30" => NSF30FunctionKey,
        "f31" => NSF31FunctionKey,
        "f32" => NSF32FunctionKey,
        "f33" => NSF33FunctionKey,
        "f34" => NSF34FunctionKey,
        "f35" => NSF35FunctionKey,
        _ => return Cow::Borrowed(key),
    };
    Cow::Owned(String::from_utf16(&[code as u16]).unwrap())
}
/// Update one menu item's key equivalent without rebuilding the menu bar.
pub fn rebind(i: usize, key: &str) {
    with(i, |item| {
        if key.is_empty() {
            item.setKeyEquivalent(&NSString::from_str(""));
            item.setKeyEquivalentModifierMask(NSEventModifierFlags::empty());
            return;
        }
        let Ok(ks) = gpui::Keystroke::parse_with_os(key, gpui::OperatingSystem::Mac) else {
            item.setKeyEquivalent(&NSString::from_str(""));
            item.setKeyEquivalentModifierMask(NSEventModifierFlags::empty());
            return;
        };
        let mut mask = NSEventModifierFlags::empty();
        if ks.modifiers.platform {
            mask |= NSEventModifierFlags::Command;
        }
        if ks.modifiers.control {
            mask |= NSEventModifierFlags::Control;
        }
        if ks.modifiers.alt {
            mask |= NSEventModifierFlags::Option;
        }
        if ks.modifiers.shift {
            mask |= NSEventModifierFlags::Shift;
        }
        item.setKeyEquivalent(&NSString::from_str(menu_equivalent(&ks.key).as_ref()));
        item.setAllowsAutomaticKeyEquivalentLocalization(false);
        item.setKeyEquivalentModifierMask(mask);
    })
}
