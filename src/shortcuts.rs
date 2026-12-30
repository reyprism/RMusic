use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::{Foundation::HWND, UI::Input::KeyboardAndMouse::*};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Shortcuts {
    pub prev: String,
    pub toggle: String,
    pub next: String,
    pub window: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            prev: "Ctrl+Alt+ArrowLeft".into(),
            toggle: "Ctrl+Alt+Space".into(),
            next: "Ctrl+Alt+ArrowRight".into(),
            window: "Ctrl+Alt+M".into(),
        }
    }
}

// Store the keyboard code, not a localized display string or a layout-dependent character.
fn parse(chord: &str) -> Result<(u32, u32)> {
    let mut parts = chord.split('+');
    let key = parts.next_back().unwrap_or_default();
    let mut mods = 0;
    for part in parts {
        let flag = match part {
            "Ctrl" => MOD_CONTROL,
            "Alt" => MOD_ALT,
            "Shift" => MOD_SHIFT,
            _ => bail!(crate::i18n::tr("不支持的修饰键", "Unsupported modifier")),
        };
        ensure!(
            mods & flag == 0,
            crate::i18n::tr("快捷键包含重复的修饰键", "Duplicate modifier in shortcut")
        );
        mods |= flag;
    }
    let vk = match key {
        "ArrowLeft" => VK_LEFT,
        "ArrowRight" => VK_RIGHT,
        "ArrowUp" => VK_UP,
        "ArrowDown" => VK_DOWN,
        "Space" => VK_SPACE,
        "Home" => VK_HOME,
        "End" => VK_END,
        "PageUp" => VK_PRIOR,
        "PageDown" => VK_NEXT,
        "Insert" => VK_INSERT,
        "Delete" => VK_DELETE,
        _ if key.len() == 1
            && (key.as_bytes()[0].is_ascii_uppercase() || key.as_bytes()[0].is_ascii_digit()) =>
        {
            key.as_bytes()[0] as u16
        }
        _ => {
            let n = key.strip_prefix('F').and_then(|v| v.parse::<u16>().ok());
            let Some(n @ (1..=11 | 13..=24)) = n else {
                bail!(crate::i18n::tr(
                    "请使用字母、数字、空格、方向键、导航键或功能键（F12 除外）",
                    "Use a letter, number, Space, arrow, navigation or function key except F12"
                ));
            };
            VK_F1 + n - 1
        }
    };
    ensure!(
        mods & (MOD_CONTROL | MOD_ALT) != 0 || (VK_F1..=VK_F24).contains(&vk),
        crate::i18n::tr(
            "请同时按住 Ctrl 或 Alt，功能键可单独使用",
            "Hold Ctrl or Alt, or use a function key on its own"
        )
    );
    Ok((mods | MOD_NOREPEAT, vk as u32))
}

impl Shortcuts {
    // The position in this array is also the Win32 registration ID minus one.
    pub fn entries(&self) -> [(&'static str, &str); 4] {
        [
            ("prev", &self.prev),
            ("toggle", &self.toggle),
            ("next", &self.next),
            ("window", &self.window),
        ]
    }
    pub fn validate(&self) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for (_, chord) in self.entries() {
            ensure!(
                seen.insert(parse(chord)?),
                crate::i18n::tr(
                    "快捷键重复，请换一个组合键",
                    "Shortcut already assigned. Try another combination."
                )
            );
        }
        Ok(())
    }
    pub fn unregister(&self, hwnd: HWND) {
        for id in 1..=self.entries().len() {
            unsafe { UnregisterHotKey(hwnd, id as i32) };
        }
    }
    pub fn register(&self, hwnd: HWND) -> Result<()> {
        self.validate()?;
        for (i, (_, chord)) in self.entries().into_iter().enumerate() {
            let (mods, vk) = parse(chord)?;
            if unsafe { RegisterHotKey(hwnd, i as i32 + 1, mods, vk) } == 0 {
                self.unregister(hwnd);
                bail!(crate::tr_format!(
                    "快捷键 {chord} 被占用或不可用，请换一个组合键",
                    "Shortcut {chord} is unavailable. Try another combination."
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_actions_and_virtual_keys_match() {
        let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        let keys = Shortcuts::default();
        assert!(keys.validate().is_ok());
        let events = keys
            .entries()
            .map(|(action, key)| (action, parse(key).unwrap()));
        assert_eq!(
            events,
            [
                ("prev", (mods, VK_LEFT as u32)),
                ("toggle", (mods, VK_SPACE as u32)),
                ("next", (mods, VK_RIGHT as u32)),
                ("window", (mods, VK_M as u32)),
            ]
        );
    }

    #[test]
    fn rejects_unsafe_or_duplicate_chords_before_registration() {
        for chord in [
            "",
            "M",
            "Shift+3",
            "Ctrl+Ctrl+K",
            "Ctrl+Alt",
            "Alt+F12",
            "F25",
            "Win+X",
        ] {
            assert!(parse(chord).is_err(), "{chord}");
        }
        let mut keys = Shortcuts {
            toggle: "Alt+Ctrl+M".into(),
            ..Default::default()
        };
        assert!(keys.validate().is_err());
        keys.toggle = "Ctrl+Shift+F8".into();
        assert!(keys.validate().is_ok());
        assert_eq!(parse("F9").unwrap(), (MOD_NOREPEAT, VK_F9 as u32));
        assert_eq!(
            parse("Alt+0").unwrap(),
            (MOD_ALT | MOD_NOREPEAT, VK_0 as u32)
        );
    }
}
