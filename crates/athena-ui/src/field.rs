//! The one way a text field is made, taken from Peersus.
//!
//! Every field of the interface (the Access search, a name, a connect code, the terminal's line) is built here and nowhere else,
//! so that what a field IS decides how it behaves, in one place. A rule added here reaches every field; a field built by hand
//! somewhere else would miss it. `tests::no_field_is_built_by_hand` scans every source file of the crate and fails if one is.
//!
//! WHAT A FIELD IS is data, a [`Profile`]: plain properties, none of them tied to a screen. The kinds the application knows
//! ([`Profile::TEXT`], [`Profile::SEARCH`], [`Profile::ADDRESS`]) are only values of that type; the behaviour looks at the
//! properties, never at which kind it was given. A property is added only together with the code that acts on it.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use freya::{prelude::*, text_edit::UseEditable};

use crate::theme::Rgb;

/// How a field behaves. Every property is acted on in [`field`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    /// The role the field has for assistive technology, and so for a phone's keyboard, which is chosen by role (a search key,
    /// an address keyboard without corrections). `None` is a plain text field.
    pub role: Option<Role>,
}

/// The roles a field can take. Adding one is a line here and in [`Role::accessibility`]; no field has to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Search,
    Address,
}

impl Role {
    /// The toolkit's own name for this role.
    pub fn accessibility(self) -> AccessibilityRole {
        match self {
            Role::Search => AccessibilityRole::SearchInput,
            Role::Address => AccessibilityRole::UrlInput,
        }
    }
}

impl Profile {
    /// Free text: a name.
    pub const TEXT: Profile = Profile { role: None };
    /// A query typed to find something in a list.
    pub const SEARCH: Profile = Profile {
        role: Some(Role::Search),
    };
    /// Something typed exactly, never corrected by the keyboard: a connect code, an address, a command.
    pub const ADDRESS: Profile = Profile {
        role: Some(Role::Address),
    };
}

thread_local! {
    /// The press that last landed in a field: the cell the toolkit makes once for a press and hands to every element it passes
    /// through. Kept, never written: holding it is what makes it that press and no later one. See [`took_press`].
    static PRESSED: Cell<Option<Rc<RefCell<bool>>>> = const { Cell::new(None) };
}

/// Whether this press landed in a text field before it came here. Holding a finger in a field selects the word under it, so
/// what is around the field asks this before taking the same hold as its own (a card that lifts when held). The press itself
/// still passes on: a list scrolls from a finger that started on a field. Asked once for a press; a press that reached nothing
/// that asks is forgotten at the next one.
pub(crate) fn took_press<D>(press: &Event<D>) -> bool {
    PRESSED
        .take()
        .is_some_and(|taken| Rc::ptr_eq(&taken, &press.get_prevent_default()))
}

/// A field being made: shaped with [`Field::with`], and an element where it is placed. Only this module takes the `Input` out
/// of it, so no field reaches a screen without what [`From<Field>`] puts around it.
pub(crate) struct Field(Input);

impl Field {
    /// Shape the field with the toolkit's own setters (its placeholder, its width).
    pub(crate) fn with(self, shape: impl FnOnce(Input) -> Input) -> Self {
        Field(shape(self.0))
    }
}

impl From<Field> for Element {
    fn from(field: Field) -> Self {
        rect()
            .on_pointer_down(|e: Event<PointerEventData>| {
                PRESSED.set(Some(e.get_prevent_default()));
            })
            .child(field.0)
            .into()
    }
}

/// A text field with the given profile over `value`. The only constructor of a field; see the module's documentation.
pub(crate) fn field(profile: Profile, value: impl Into<WritableSetter<String>>) -> Field {
    profiled(profile, Input::new(value))
}

/// The same field as [`field`], over an editor the caller drives (its text, cursor and history).
pub(crate) fn field_over(profile: Profile, editor: UseEditable) -> Field {
    profiled(profile, Input::new_with_editor(editor))
}

fn profiled(profile: Profile, input: Input) -> Field {
    Field(match profile.role {
        Some(role) => input.role(role.accessibility()),
        None => input,
    })
}

/// How a field is submitted. Enter always submits; [`Submit::button`] only decides whether a visible Enter button inside the
/// field submits too.
pub(crate) struct Submit {
    pub on_submit: EventHandler<()>,
    /// Show the Enter button at the end of the field.
    pub button: bool,
    /// Whether submitting is possible now; the button is disabled otherwise.
    pub enabled: bool,
    /// The colour of the button's mark.
    pub colour: Rgb,
}

/// Give `field` its submit behaviour: the one place a field's Enter key and Enter button are wired.
pub(crate) fn submit(field: Field, submit: Submit) -> Field {
    let Submit {
        on_submit,
        button,
        enabled,
        colour,
    } = submit;
    let on_enter = on_submit.clone();
    field.with(move |input| {
        let input = input.on_submit(move |_| on_enter.call(()));
        if !button {
            return input;
        }
        input.trailing(
            Button::new()
                .layout_variant(ButtonLayoutVariant::Compact)
                .enabled(enabled)
                .child(label().text("↵").font_size(18.).color(colour))
                .on_press(move |_| on_submit.call(())),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a card that lifts when held relies on. A press that passed through a field says so to what is around it, once; a
    /// press beside the field does not, also right after a field elsewhere took a press that nothing asked about. The fields
    /// here take no presses of their own, as a field on a phone leaves a press to pass on (on a computer the toolkit's field
    /// keeps a mouse press to itself, and nothing around it hears of it at all).
    #[test]
    fn a_press_in_a_field_is_known_as_the_fields_and_the_next_press_beside_it_is_not() {
        use freya_testing::prelude::*;

        let still = |text: State<String>| {
            field(Profile::TEXT, text).with(|input| input.enabled(false).width(Size::px(300.)))
        };
        let (mut test, seen) = TestingRunner::new(
            move || {
                let mut seen = use_consume::<State<Vec<bool>>>();
                let (inside, outside) = (use_state(String::new), use_state(String::new));
                rect()
                    .child(
                        rect()
                            .on_pointer_down(move |e: Event<PointerEventData>| {
                                let taken = took_press(&e);
                                seen.write().push(taken);
                            })
                            .child(rect().height(Size::px(100.)).child(still(inside)))
                            .child(rect().width(Size::px(300.)).height(Size::px(100.))),
                    )
                    .child(rect().height(Size::px(100.)).child(still(outside)))
            },
            (400., 300.).into(),
            |runner| runner.provide_root_context(|| State::create(Vec::<bool>::new())),
            1.,
        );
        test.sync_and_update();
        let mut press = |at: (f64, f64)| {
            test.press_touch_at(at);
            test.sync_and_update();
            test.release_touch_at(at);
            test.sync_and_update();
        };
        // A field is under 30 high here: 15 down from the top of its row is well inside it.
        let (in_field, beside, field_elsewhere) = ((60., 15.), (60., 150.), (60., 215.));

        press(in_field);
        assert_eq!(*seen.peek(), [true], "a press in the field is the field's");
        press(beside);
        assert_eq!(*seen.peek(), [true, false], "a press beside it is not");
        press(field_elsewhere);
        assert_eq!(
            seen.peek().len(),
            2,
            "a field outside is not heard by this one's surroundings"
        );
        press(beside);
        assert_eq!(
            *seen.peek(),
            [true, false, false],
            "what another field took is not carried to a later press"
        );
    }

    #[test]
    fn every_role_names_a_distinct_toolkit_role() {
        let all = [Role::Search, Role::Address].map(Role::accessibility);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b, "two roles would give the keyboard the same hint");
            }
        }
    }

    /// Every field is built through [`field`]. A field made by hand skips whatever the profiles decide. Every source file of the
    /// crate is read, so a file added later cannot escape; comments, this module and test code are not screens.
    #[test]
    fn no_field_is_built_by_hand() {
        let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut by_hand = Vec::new();
        let mut scanned = 0;
        for entry in std::fs::read_dir(&sources).unwrap().flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs")
                || path.file_name().and_then(|n| n.to_str()) == Some("field.rs")
            {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            scanned += 1;
            // Only the trailing test module is not a screen; cutting at the first `#[cfg(test)]` would drop everything after a
            // test-only import near the top of a file.
            let production = source
                .split("#[cfg(test)]\nmod tests")
                .next()
                .unwrap_or(&source);
            for (number, line) in production.lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                if code.contains("Input::new(") || code.contains("Input::new_with_editor(") {
                    by_hand.push(format!(
                        "{}:{}: {}",
                        path.file_name().unwrap().to_string_lossy(),
                        number + 1,
                        code.trim()
                    ));
                }
            }
        }
        assert!(
            scanned > 10,
            "the scan found only {scanned} files; it is not looking where the screens are"
        );
        assert!(
            by_hand.is_empty(),
            "build these through crate::field::field with the Profile they are: {by_hand:#?}"
        );
    }
}
