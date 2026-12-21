//! Native IMK commands: one checked language, explicit actions, no extra tray UI.

use objc2::rc::Retained;
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use qiyan_core::InputMode;

pub fn for_mode(mode: InputMode) -> Option<Retained<NSMenu>> {
    let mtm = MainThreadMarker::new()?;
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for (entry, title, action) in [
        (InputMode::Chinese, "中文输入", sel!(selectChinese:)),
        (InputMode::English, "英文输入", sel!(selectEnglish:)),
    ] {
        // SAFETY: the IMK controller implements both actions and receives them
        // through doCommandBySelector:commandDictionary:.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::new(),
            )
        };
        item.setEnabled(true);
        item.setState(if mode == entry {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        menu.addItem(&item);
    }
    let hint = NSMenuItem::new(mtm);
    hint.setTitle(&NSString::from_str("单独按 Shift 切换中英文"));
    hint.setEnabled(false);
    menu.addItem(&hint);
    Some(menu)
}

#[derive(serde::Serialize)]
pub struct MenuEntry {
    title: String,
    checked: bool,
    enabled: bool,
    action: Option<String>,
}

/// Main-thread diagnostic for the exact menu builder used by the live host.
pub fn inspect() -> Result<Vec<Vec<MenuEntry>>, String> {
    [InputMode::Chinese, InputMode::English]
        .into_iter()
        .map(|mode| {
            let menu = for_mode(mode).ok_or("menu inspection requires the main thread")?;
            Ok(menu
                .itemArray()
                .iter()
                .map(|item| MenuEntry {
                    title: item.title().to_string(),
                    checked: item.state() == NSControlStateValueOn,
                    enabled: item.isEnabled(),
                    action: item
                        .action()
                        .map(|action| action.name().to_string_lossy().into_owned()),
                })
                .collect())
        })
        .collect()
}
