//! Native IMK commands: one checked language, explicit actions, no extra tray UI.

use objc2::rc::Retained;
use objc2::{sel, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use qiyan_core::{InputMode, PunctuationMode};

pub fn for_state(mode: InputMode, punctuation: PunctuationMode) -> Option<Retained<NSMenu>> {
    let mtm = MainThreadMarker::new()?;
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for (index, (checked, title, action)) in [
        (mode == InputMode::Chinese, "中文输入", sel!(selectChinese:)),
        (mode == InputMode::English, "英文输入", sel!(selectEnglish:)),
        (
            punctuation == PunctuationMode::Chinese,
            "中文输入时使用中文标点",
            sel!(selectChinesePunctuation:),
        ),
        (
            punctuation == PunctuationMode::English,
            "中文输入时使用英文标点",
            sel!(selectEnglishPunctuation:),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if index == 2 {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        // SAFETY: IMK dispatches these selectors to the controller, which
        // implements every action in the menu.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(action),
                &NSString::new(),
            )
        };
        item.setEnabled(true);
        item.setState(if checked {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        menu.addItem(&item);
    }
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    let hint = NSMenuItem::new(mtm);
    hint.setTitle(&NSString::from_str("Shift / Shift+Space 切换中英文"));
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
    [
        (InputMode::Chinese, PunctuationMode::Chinese),
        (InputMode::Chinese, PunctuationMode::English),
        (InputMode::English, PunctuationMode::Chinese),
        (InputMode::English, PunctuationMode::English),
    ]
    .into_iter()
    .map(|(mode, punctuation)| {
        let menu =
            for_state(mode, punctuation).ok_or("menu inspection requires the main thread")?;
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
