//! Terminal typography is local to the app. A CLI terminal uses the caller's own emulator.
use crate::theme::Rgb;
use bytes::Bytes;
use freya::prelude::*;

use std::borrow::Cow;

pub type FontReply = tokio::sync::oneshot::Sender<Result<Option<Vec<u8>>, String>>;

/// File selection is platform-specific. Cancellation is not an error and does not change the selection.
pub trait FontPicker {
    fn pick(&self, reply: FontReply) -> Result<(), String>;
    fn saved(&self) -> Option<Vec<u8>>;
    fn save(&self, bytes: &[u8]) -> Result<(), String>;
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct TerminalFont {
    pub id: &'static str,
    pub name: &'static str,
    pub family: Cow<'static, str>,
    pub display_name: Option<String>,
    pub ligatures: bool,
}

impl TerminalFont {
    pub const PREFERENCE: &str = "terminal.font";
    pub const LIGATURES: &str = "terminal.ligatures";
    pub const ALL: [Self; 3] = [
        Self {
            id: "jetbrains",
            name: "JetBrains",
            family: Cow::Borrowed("JetBrainsMono Nerd Font Mono"),
            display_name: None,
            ligatures: true,
        },
        Self {
            id: "fira",
            name: "Fira Code",
            family: Cow::Borrowed("FiraCode Nerd Font Mono"),
            display_name: None,
            ligatures: true,
        },
        Self {
            id: "system",
            name: "System",
            family: Cow::Borrowed("monospace"),
            display_name: None,
            ligatures: true,
        },
    ];

    pub fn from_id(id: &str, custom: Option<&Self>) -> Option<Self> {
        Self::ALL
            .into_iter()
            .chain(custom.cloned())
            .find(|font| font.id == id)
    }

    pub fn custom(bytes: &[u8]) -> Result<Self, String> {
        let invalid = "Choose a valid TrueType or OpenType font.";
        if !bytes.starts_with(b"\0\x01\0\0") && !bytes.starts_with(b"OTTO") {
            return Err(invalid.into());
        }
        let face = skia_safe::FontMgr::custom_empty()
            .unwrap_or_default()
            .new_from_data(skia_safe::Data::new_copy(bytes), None)
            .ok_or(invalid)?;
        // A fresh alias keeps a replacement distinct even when both files advertise the same family.
        Ok(Self {
            id: "custom",
            name: "Custom",
            family: Cow::Owned(format!("Terminal-{}", face.unique_id())),
            display_name: Some(
                face.family_name()
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(64)
                    .collect(),
            ),
            ligatures: true,
        })
    }

    pub fn line(&self, text: impl Into<String>, ink: Rgb, size: f32) -> Label {
        self.style(label().text(text.into()).color(ink).font_size(size))
    }

    pub fn style<T: TextStyleExt>(&self, element: T) -> T {
        let enabled = i32::from(self.ligatures);
        element
            .font_family(self.family.clone())
            .font_family("Noto Color Emoji")
            .font_family("Apple Color Emoji")
            .font_family("Segoe UI Emoji")
            .font_family("Noto Sans Mono CJK SC")
            .font_family("Noto Sans CJK JP")
            .ui_monospace_font()
            .font_feature(("calt", enabled))
            .font_feature(("liga", enabled))
    }
}

pub(crate) fn choose(ctx: &crate::Ctx) {
    let Some(picker) = ctx.link.0.fonts() else {
        return;
    };
    let (reply, result) = tokio::sync::oneshot::channel();
    if let Err(error) = picker.pick(reply) {
        ctx.say(Err(error));
        return;
    }
    let mut ctx = ctx.clone();
    let platform = Platform::get();
    spawn(async move {
        let selected = match result.await {
            Ok(Ok(Some(bytes))) => bytes,
            Ok(Err(error)) => return ctx.say(Err(error)),
            Ok(Ok(None)) | Err(_) => return,
        };
        let Some(picker) = ctx.link.0.fonts() else {
            return;
        };
        let apply = || -> Result<TerminalFont, String> {
            let mut font = TerminalFont::custom(&selected)?;
            picker.save(&selected)?;
            font.ligatures = ctx.terminal_font.peek().ligatures;
            Ok(font)
        };
        match apply() {
            Err(error) => ctx.say(Err(error)),
            Ok(font) => {
                platform.load_font(font.family.clone(), selected);
                ctx.custom_font.set(Some(font.clone()));
                if let Err(error) = ctx.link.0.set_preference(TerminalFont::PREFERENCE, font.id) {
                    ctx.say(Err(error));
                } else {
                    ctx.terminal_font.set(font);
                }
            }
        }
    });
}

pub(crate) fn launch() -> LaunchConfig {
    LaunchConfig::new()
        .with_font(
            TerminalFont::ALL[0].family.clone(),
            Bytes::from_static(include_bytes!(
                "../../../assets/fonts/JetBrainsMono/JetBrainsMonoNerdFontMono-Regular.ttf"
            )),
        )
        .with_font(
            TerminalFont::ALL[1].family.clone(),
            Bytes::from_static(include_bytes!(
                "../../../assets/fonts/FiraCode/FiraCodeNerdFontMono-Regular.ttf"
            )),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_import_is_rejected_and_saved_selection_requires_loadable_data() {
        assert!(TerminalFont::custom(b"OTTOtruncated").is_err());
        assert!(TerminalFont::custom(b"other file").is_err());
        assert!(TerminalFont::from_id("custom", None).is_none());
        let font = TerminalFont::custom(include_bytes!(
            "../../../assets/fonts/FiraCode/FiraCodeNerdFontMono-Regular.ttf"
        ))
        .unwrap();
        assert!(font.display_name.as_ref().unwrap().contains("Fira"));
        assert_eq!(
            TerminalFont::from_id("custom", Some(&font)).unwrap().family,
            font.family
        );
    }
}
