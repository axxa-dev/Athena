//! The one bridge between Athena's text fields and the Android input method, taken from Peersus.
//!
//! A `NativeActivity` has no editor view, so a soft keyboard could only send key events: no composition, no commit of a
//! whole word, no paste from its clipboard panel, no input type. The activity's `TextInputTarget` is that editor view and
//! this module is its other half. Nothing here knows a field: what the keyboard is told comes from the focused node's
//! accessibility role, and what the keyboard does arrives as the same key and preedit events a physical keyboard produces,
//! so every field handles it with its own editing code.
//!
//! An Android editor tells the input method what it holds, and the keyboard edits by it: its corrections, the capital at the
//! start of a sentence, its cursor keys and selection. The focused field's text, selection and composition are told to the
//! activity as they change ([`editor_observer`]), as an Android text field tells them; a secret field's are never told, and
//! its text never crosses to Java. Where the keyboard sets the selection or takes a finished word back into composition, the
//! field is asked to (`InputEditorRequest`). NOTHING IS LOGGED HERE.
#![allow(unsafe_code)]

use std::{
    collections::VecDeque,
    sync::{Arc, LazyLock, Mutex},
};

use freya::prelude::*;
use freya_core::integration::{ImeEventName, KeyboardEventName, PlatformEvent};
use freya_winit::{
    integration::is_ime_role,
    plugins::{FreyaPlugin, PluginEvent, PluginHandle},
    renderer::{RendererMessage, RendererWindowMessage, RendererWindowPayload},
};
use jni::{
    EnvUnowned,
    errors::{Error, ThrowRuntimeExAndDefault},
    objects::{JClass, JString},
    sys::{jboolean, jint},
};
use winit::window::WindowId;

use crate::java::Activity;

/// The window that receives what the keyboard does. Java calls in on its own thread, so it reaches the window through the
/// renderer's event loop, which is what the handle sends to.
static TARGET: Mutex<Option<(PluginHandle, WindowId)>> = Mutex::new(None);
/// The focused field while it is an editor, so that a keyboard appearing can scroll it back into view.
static FOCUSED_EDITOR: Mutex<Option<AccessibilityId>> = Mutex::new(None);
/// What the field that last changed holds, and which field it is: told to the keyboard when that field is the focused one,
/// also when it changed before focus reached it.
static LATEST: Mutex<Option<(AccessibilityId, InputEditorState)>> = Mutex::new(None);
/// The edits the keyboard asked of the focused field, with the field that had focus when it asked, taken by it at the next
/// unidentified key. One asked of a field that has since lost focus is dropped, never applied to the next.
static REQUESTS: Mutex<VecDeque<(AccessibilityId, InputEditorRequest)>> =
    Mutex::new(VecDeque::new());
/// The activity, which alone can show and hide the keyboard.
static ACTIVITY: Mutex<Option<Arc<Activity>>> = Mutex::new(None);
/// How tall the keyboard is now, in the screen's pixels, as the window's insets say it: 0 when it is closed. Java reports every
/// change (each frame of its animation); the root lays the interface out above it.
static KEYBOARD: LazyLock<tokio::sync::watch::Sender<i32>> =
    LazyLock::new(|| tokio::sync::watch::channel(0).0);

/// What the keyboard is told about the focused field. The numbers are the contract with `TextInputTarget.java`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Editor {
    None = 0,
    Text = 1,
    Multiline = 2,
    Secret = 3,
    Search = 4,
    Address = 5,
    Email = 6,
    Number = 7,
    Phone = 8,
}

fn editor_for(role: AccessibilityRole) -> Editor {
    match role {
        AccessibilityRole::PasswordInput => Editor::Secret,
        AccessibilityRole::MultilineTextInput | AccessibilityRole::Terminal => Editor::Multiline,
        AccessibilityRole::SearchInput => Editor::Search,
        AccessibilityRole::UrlInput => Editor::Address,
        AccessibilityRole::EmailInput => Editor::Email,
        AccessibilityRole::NumberInput => Editor::Number,
        AccessibilityRole::PhoneNumberInput => Editor::Phone,
        role if is_ime_role(role) => Editor::Text,
        _ => Editor::None,
    }
}

pub struct TextInputPlugin;

impl TextInputPlugin {
    pub fn new(activity: Arc<Activity>) -> Self {
        if let Ok(mut kept) = ACTIVITY.lock() {
            *kept = Some(activity);
        }
        Self
    }
}

impl FreyaPlugin for TextInputPlugin {
    fn plugin_id(&self) -> &'static str {
        "text-input"
    }

    fn on_event(&mut self, event: &mut PluginEvent, handle: PluginHandle) {
        match event {
            PluginEvent::WindowCreated { window, .. }
            | PluginEvent::WindowResumed { window, .. } => {
                if let Ok(mut target) = TARGET.lock() {
                    *target = Some((handle, window.id()));
                }
            }
            PluginEvent::WindowClosed { window, .. } => {
                if let Ok(mut target) = TARGET.lock()
                    && target.as_ref().is_some_and(|(_, id)| *id == window.id())
                {
                    *target = None;
                }
            }
            _ => {}
        }
    }

    fn root_component(&self, root: Element) -> Element {
        TextInputRoot { inner: root }.into_element()
    }
}

#[derive(Clone)]
struct TextInputRoot {
    inner: Element,
}

impl PartialEq for TextInputRoot {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

fn activity() -> Option<Arc<Activity>> {
    ACTIVITY.lock().ok().and_then(|kept| kept.clone())
}

fn focused_editor() -> Option<AccessibilityId> {
    FOCUSED_EDITOR.lock().ok().and_then(|focused| *focused)
}

/// Tell the activity which editor the keyboard needs; `Editor::None` gives the keyboard up, and `show` brings back one the
/// person closed. What the focused field holds is told right after, so that the keyboard never keeps another field's text:
/// nothing for a secret field, or one not described yet.
fn tell_keyboard(editor: Editor, show: bool) {
    if let Some(activity) = activity()
        && let Err(error) = activity.set_text_editor(editor as i32, show)
    {
        log::warn!("could not tell the keyboard about the field: {error}");
    }
    let focused = focused_editor();
    let latest = LATEST.lock().ok().and_then(|latest| {
        latest
            .as_ref()
            .filter(|(id, _)| Some(*id) == focused && editor != Editor::Secret)
            .map(|(_, state)| state.clone())
    });
    tell_state(latest.as_ref());
}

/// Tell the activity what the focused field holds, in UTF-16 units as Android counts; `None` is an empty field.
fn tell_state(state: Option<&InputEditorState>) {
    let unit = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    let (text, (anchor, cursor), composing) = state.map_or(("", (0, 0), None), |state| {
        (state.text.as_str(), state.selection, state.composing)
    });
    let composing = composing.map_or((-1, -1), |(from, to)| (unit(from), unit(to)));
    if let Some(activity) = activity()
        && let Err(error) = activity.set_text_state(text, (unit(anchor), unit(cursor)), composing)
    {
        log::warn!("could not tell the keyboard what the field holds: {error}");
    }
}

/// How a field tells what it holds: only the focused field reaches the keyboard. A masked field never calls it, and a field
/// the keyboard is told is secret is not told either way.
pub fn editor_observer() -> InputEditorObserver {
    InputEditorObserver(std::rc::Rc::new(|id, state| {
        let role = Platform::get()
            .current_window()
            .focused_accessibility_node
            .peek()
            .role();
        if editor_for(role) == Editor::Secret {
            return;
        }
        if let Ok(mut latest) = LATEST.lock() {
            *latest = Some((id, state.clone()));
        }
        if focused_editor() == Some(id) {
            tell_state(Some(state));
        }
    }))
}

/// Where the focused field takes what the keyboard asked of it: only what was asked while it had focus.
pub fn editor_requests() -> InputEditorRequests {
    InputEditorRequests(std::rc::Rc::new(|| {
        let focused = *Platform::get()
            .current_window()
            .focused_accessibility_id
            .peek();
        let mut queue = REQUESTS.lock().ok()?;
        while let Some((asked_of, request)) = queue.pop_front() {
            if asked_of == focused {
                return Some(request);
            }
        }
        None
    }))
}

impl Component for TextInputRoot {
    fn render(&self) -> impl IntoElement {
        // Tell the keyboard what the focused field is, whenever that changes: another field, or another kind of field. The focused
        // node itself changes far more often (its place moves as the keyboard opens or closes the room under it); telling the
        // keyboard again then reopened a keyboard the person had just closed with Back.
        let mut told = use_state(|| None::<(AccessibilityId, Editor)>);
        use_side_effect(move || {
            let window = Platform::get().current_window();
            let editor = editor_for(window.focused_accessibility_node.read().role());
            let id = *window.focused_accessibility_id.peek();
            if let Ok(mut focused) = FOCUSED_EDITOR.lock() {
                *focused = (editor != Editor::None).then_some(id);
            }
            if *told.peek() == Some((id, editor)) {
                return;
            }
            told.set(Some((id, editor)));
            if let Ok(mut queue) = REQUESTS.lock() {
                // What was asked of the field that had focus is not for this one.
                queue.clear();
            }
            // A field taking the keyboard shows it (Java does, on a change of focus).
            tell_keyboard(editor, false);
        });
        // The keyboard covers the bottom of the surface, which stays the whole window: the interface is laid out in what is left
        // above it, as a window that the keyboard resizes would be, so a field and the bar under it stay in sight.
        let mut keyboard = use_state(|| *KEYBOARD.borrow());
        use_hook(move || {
            let mut changes = KEYBOARD.subscribe();
            spawn(async move {
                while changes.changed().await.is_ok() {
                    let height = *changes.borrow_and_update();
                    keyboard.set_if_modified(height);
                }
            })
        });
        let scale = *Platform::get().current_window().scale_factor.read();
        let covered = keyboard_room(*keyboard.read(), scale);
        rect()
            .width(Size::fill())
            .height(Size::fill())
            .padding((0., 0., covered, 0.))
            .child(self.inner.clone())
    }
}

/// The keyboard's height in the screen's pixels as room at the window's own scale.
fn keyboard_room(height: i32, scale: f64) -> f32 {
    if scale <= 0. {
        return 0.;
    }
    (f64::from(height.max(0)) / scale) as f32
}

/// What a press on the already focused field does: bring back the keyboard the person closed, as an Android text field
/// does. The activity shows it only if it is hidden.
pub fn pressed_again() -> InputPressedAgain {
    InputPressedAgain(std::rc::Rc::new(|| {
        let window = Platform::get().current_window();
        let editor = editor_for(window.focused_accessibility_node.peek().role());
        if editor != Editor::None {
            tell_keyboard(editor, true);
        }
    }))
}

fn send(events: impl IntoIterator<Item = PlatformEvent>) {
    let Ok(target) = TARGET.lock() else { return };
    let Some((handle, window)) = target.as_ref() else {
        return;
    };
    for event in events {
        handle.send_platform_event(event, *window);
    }
}

fn press(key: Key, modifiers: Modifiers) -> [PlatformEvent; 2] {
    [KeyboardEventName::KeyDown, KeyboardEventName::KeyUp].map(|name| PlatformEvent::Keyboard {
        name,
        key: key.clone(),
        code: Code::Unidentified,
        modifiers,
    })
}

fn preedit(text: String) -> PlatformEvent {
    PlatformEvent::ImePreedit {
        name: ImeEventName::Preedit,
        cursor: None,
        text,
    }
}

/// The keyboard changed how much of the window is visible: scroll the focused field back into view, with the toolkit's own
/// "scroll into view" action. Focusing it again would not do: the toolkit scrolls to a field only when the focus moves to it,
/// and it already has the focus.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_reveal<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
) {
    let outcome = env.with_env(|_| -> Result<(), Error> {
        let Some(focused) = focused_editor() else {
            return Ok(());
        };
        let Ok(target) = TARGET.lock() else {
            return Ok(());
        };
        if let Some((handle, window_id)) = target.as_ref() {
            handle.send_renderer_message(RendererMessage::Window(RendererWindowMessage {
                window_id: *window_id,
                payload: RendererWindowPayload::Accessibility(
                    accesskit_xplat::WindowEvent::ActionRequested(accesskit::ActionRequest {
                        action: accesskit::Action::ScrollIntoView,
                        target_tree: accesskit::TreeId::ROOT,
                        target_node: focused,
                        data: None,
                    }),
                ),
            }));
        }
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// The keyboard's height changed (0: it closed), in the screen's pixels.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_keyboard<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
    height: jint,
) {
    KEYBOARD.send_replace(height);
}

/// The keyboard's text in composition (a word being typed); empty ends it.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_compose<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    text: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        send([preedit(text.try_to_string(env)?)]);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// Text the keyboard commits: a typed character, a finished word, a paste from its clipboard panel.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_commit<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    text: JString<'local>,
) {
    let outcome = env.with_env(|env| -> Result<(), Error> {
        let text = text.try_to_string(env)?;
        if !text.is_empty() {
            let mut events = vec![preedit(String::new())];
            events.extend(press(Key::Character(text.into()), Modifiers::empty()));
            send(events);
        }
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// Characters the keyboard removes before and after the cursor.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_delete<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    before: jint,
    after: jint,
) {
    let outcome = env.with_env(|_| -> Result<(), Error> {
        let backspaces = (0..before.max(0))
            .flat_map(|_| press(Key::Named(NamedKey::Backspace), Modifiers::empty()));
        let deletes =
            (0..after.max(0)).flat_map(|_| press(Key::Named(NamedKey::Delete), Modifiers::empty()));
        send(backspaces.chain(deletes).collect::<Vec<_>>());
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// The keyboard's action key (done, search, go) and its editing menu. The numbers are `TextInputTarget`'s.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_action<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    action: jint,
) {
    let outcome = env.with_env(|_| -> Result<(), Error> {
        let shortcut = |letter: &str| press(Key::Character(letter.into()), Modifiers::CONTROL);
        let events = match action {
            0 => press(Key::Named(NamedKey::Enter), Modifiers::empty()),
            1 => shortcut("a"),
            2 => shortcut("c"),
            3 => shortcut("x"),
            4 => shortcut("v"),
            _ => return Ok(()),
        };
        send(events);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// Queue edits for the focused field and wake it: it takes them at an unidentified key.
fn ask(requests: impl IntoIterator<Item = InputEditorRequest>) {
    let Some(focused) = focused_editor() else {
        return;
    };
    if let Ok(mut queue) = REQUESTS.lock() {
        queue.extend(requests.into_iter().map(|request| (focused, request)));
    }
    send(press(
        Key::Named(NamedKey::Unidentified),
        Modifiers::empty(),
    ));
}

/// A count of UTF-16 units as Java gives it; a negative one is none.
fn units(n: jint) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// The keyboard put the selection there (`setSelection`): equal ends are a cursor. UTF-16 units, as Android counts.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_select<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    anchor: jint,
    cursor: jint,
) {
    let outcome = env.with_env(|_| -> Result<(), Error> {
        ask([InputEditorRequest::Select {
            anchor: units(anchor),
            cursor: units(cursor),
        }]);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// The keyboard takes that range of the text back into composition (`setComposingRegion`), to correct a finished word.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_composeRegion<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    from: jint,
    to: jint,
) {
    let outcome = env.with_env(|_| -> Result<(), Error> {
        ask([InputEditorRequest::ComposeRegion {
            from: units(from),
            to: units(to),
        }]);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// The keyboard finished the word it was composing (`finishComposingText`): the field keeps it as it holds it.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_finish<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
) {
    let outcome = env.with_env(|_| -> Result<(), Error> {
        ask([InputEditorRequest::FinishComposing]);
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

/// A cursor key of the keyboard (its editing panel, its select mode): the numbers are `TextInputTarget`'s. Shift extends the
/// selection; control goes by word, or to the very start or end.
// SAFETY: this library exports no other symbol of this name.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_athena_TextInputTarget_cursor<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    key: jint,
    shift: jboolean,
    control: jboolean,
) {
    let outcome = env.with_env(|_| -> Result<(), Error> {
        let key = match key {
            0 => NamedKey::ArrowLeft,
            1 => NamedKey::ArrowRight,
            2 => NamedKey::ArrowUp,
            3 => NamedKey::ArrowDown,
            4 => NamedKey::Home,
            5 => NamedKey::End,
            _ => return Ok(()),
        };
        let mut modifiers = Modifiers::empty();
        modifiers.set(Modifiers::SHIFT, shift);
        modifiers.set(Modifiers::CONTROL, control);
        send(press(Key::Named(key), modifiers));
        Ok(())
    });
    outcome.resolve::<ThrowRuntimeExAndDefault>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_editing_role_gets_an_editor_and_nothing_else_does() {
        assert_eq!(editor_for(AccessibilityRole::PasswordInput), Editor::Secret);
        assert_eq!(editor_for(AccessibilityRole::SearchInput), Editor::Search);
        assert_eq!(editor_for(AccessibilityRole::TextInput), Editor::Text);
        assert_eq!(editor_for(AccessibilityRole::Button), Editor::None);
        assert_eq!(editor_for(AccessibilityRole::Unknown), Editor::None);
    }

    #[test]
    fn the_keyboard_takes_its_height_at_the_windows_scale_and_nothing_when_closed() {
        assert_eq!(keyboard_room(900, 3.0), 300.);
        assert_eq!(keyboard_room(0, 2.5), 0.);
        assert_eq!(keyboard_room(-4, 2.0), 0.);
        assert_eq!(keyboard_room(900, 0.), 0.);
    }
}
