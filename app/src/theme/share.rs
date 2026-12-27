//! A theme and what was changed about it as a few lines of text, to keep or to
//! give to someone. It names the theme and writes colors as #RRGGBB, so that it
//! can be read and holds in other versions of Found.
use super::{custom::hex, *};

#[derive(Serialize, Deserialize)]
struct Shared {
    name: String,
    theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sidebar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tabs: Option<TabStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    toolbar: Option<ToolStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rows: Option<Rows>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row_contrast: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dividers: Option<Dividers>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gradient: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path_bar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    round_path_bar: Option<bool>,
}
/// Longer than any theme can be, and short enough to look at right away.
const LONGEST: usize = 4096;

fn write(p: &Preset) -> Option<String> {
    let color = |c: Option<u32>| c.map(|c| format!("#{c:06X}"));
    let o = p.touches;
    serde_json::to_string_pretty(&Shared {
        name: p.name.clone(),
        theme: all().nth(p.theme)?.name.to_owned(),
        accent: color(o.accent),
        selection: color(o.selection),
        sidebar: color(o.sidebar_tint),
        tabs: o.tabs,
        toolbar: o.tools,
        rows: o.rows,
        row_contrast: o.contrast,
        dividers: o.dividers,
        gradient: o.gradient,
        path_bar: o.no_bar.then_some(false),
        round_path_bar: o.pill_path,
    })
    .ok()
}
/// Nothing unless all of it makes sense here. Around it there can be words, or
/// the marks chats put around code.
fn read(text: &str) -> Option<Preset> {
    let text = text.get(text.find('{')?..=text.rfind('}')?)?;
    if text.len() > LONGEST {
        return None;
    }
    let s: Shared = serde_json::from_str(text).ok()?;
    let color = |c: Option<String>| match c {
        Some(c) => hex(&c).map(Some),
        None => Some(None),
    };
    let name: String = s
        .name
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    let name = name.trim();
    let mut touches = Touches {
        no_bar: s.path_bar == Some(false),
        pill_path: s.round_path_bar,
        accent: color(s.accent)?,
        selection: color(s.selection)?,
        sidebar_tint: color(s.sidebar)?,
        rows: s.rows,
        contrast: s.row_contrast,
        dividers: s.dividers,
        gradient: s.gradient,
        tabs: s.tabs,
        tools: s.toolbar,
    };
    touches.normalize();
    Some(Preset {
        name: if name.is_empty() { &s.theme } else { name }.to_owned(),
        theme: index(&s.theme)?,
        touches,
    })
}
/// The name, or with a number after it the first that is free.
fn free_name(name: &str, taken: &[Preset]) -> String {
    let free = |name: &str| !taken.iter().any(|p| p.name.eq_ignore_ascii_case(name));
    if free(name) {
        return name.to_owned();
    }
    let short: String = name.chars().take(36).collect();
    let numbered = (2..).map(|n| format!("{short} {n}"));
    numbered.into_iter().find(|n| free(n)).unwrap_or(short)
}

impl Browser {
    /// Put a theme on the clipboard: a saved one, or what is worn.
    pub(super) fn copy_theme(&self, saved: Option<Preset>, cx: &mut Cx) {
        let worn = || {
            let theme = self.settings.theme_in(self.choosing_dark());
            Some(Preset {
                name: all().nth(theme)?.name.to_owned(),
                theme,
                touches: self.settings.touches,
            })
        };
        let preset = saved.or_else(|| self.worn_preset().cloned()).or_else(worn);
        if let Some(text) = preset.as_ref().and_then(write) {
            cx.write_to_clipboard(ClipboardItem::new_string(text))
        }
    }
    /// Wear the theme on the clipboard. What is worn now is not lost: a theme
    /// with changes becomes one of the saved ones.
    pub(super) fn paste_theme(&mut self, cx: &mut Cx) {
        let text = cx.read_from_clipboard().and_then(|c| c.text());
        let Some(mut new) = text.as_deref().and_then(read) else {
            self.fail(
                tr("There is no theme to paste"),
                tr("Choose Copy as Text for a theme first, or copy the text someone sent you."),
            );
            return cx.notify();
        };
        let saved = &mut self.settings.saved_themes;
        let known = saved
            .iter()
            .find(|p| (p.theme, p.touches) == (new.theme, new.touches));
        if let Some(known) = known {
            new = known.clone()
        } else if new.touches != Touches::default() {
            new.name = free_name(&new.name, saved);
            saved.push(new.clone())
        }
        self.put_on(new, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn preset() -> Preset {
        Preset {
            name: "Fern".into(),
            theme: 3,
            touches: Touches {
                accent: Some(0x20895b),
                tabs: Some(TabStyle::Underline),
                contrast: Some(7),
                no_bar: true,
                ..Default::default()
            },
        }
    }
    #[::core::prelude::v1::test]
    fn a_theme_survives_being_sent_as_text() {
        let text = write(&preset()).unwrap();
        assert!(
            text.contains("\"#20895B\"") && !text.contains("gradient"),
            "{text}"
        );
        assert_eq!(read(&text), Some(preset()));
        assert_eq!(
            read(&format!("Try this:\n```json\n{text}\n```")),
            Some(preset())
        );
        for (id, theme) in all().enumerate() {
            let plain = Preset {
                name: theme.name.into(),
                theme: id,
                touches: Touches::default(),
            };
            assert_eq!(read(&write(&plain).unwrap()), Some(plain));
        }
    }
    #[::core::prelude::v1::test]
    fn text_that_is_no_theme_changes_nothing() {
        let long = format!(r#"{{"name":"{}","theme":"Found"}}"#, "a".repeat(LONGEST));
        for text in [
            "",
            "}{",
            "{}",
            "[1]",
            r#"{"name":"x","theme":"Nowhere"}"#,
            r#"{"name":"x","theme":"Found","accent":"blue"}"#,
            r#"{"name":"x","theme":"Found","accent":5}"#,
            r#"{"name":"x","theme":"Found","rows":"Wavy"}"#,
            r#"{"name":"x","theme":"Found","gradient":900}"#,
            &long,
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        let odd = r#"{"name":" \u0007 ","theme":"Found","gradient":200,"later":1}"#;
        let odd = read(odd).unwrap();
        assert_eq!(
            (odd.name.as_str(), odd.touches.gradient),
            ("Found", Some(STEPS))
        );
    }
    #[::core::prelude::v1::test]
    fn pasted_themes_get_names_of_their_own() {
        let mut taken = vec![preset()];
        assert_eq!(free_name("Moss", &taken), "Moss");
        assert_eq!(free_name("fern", &taken), "fern 2");
        taken[0].name = "a".repeat(40);
        assert!(free_name(&taken[0].name, &taken).chars().count() <= 40);
    }
}
