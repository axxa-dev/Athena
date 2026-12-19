# Migrate Athena and its vendored XEN together

**Athena builds from `vendor/xen`, not the live sibling. D-0010 does not affect that copy until sync.** Sync the vendored tree and migrate `crates/athena-ui` in one change; check `crates/athena-android` and include any required adjustments in the same change. Do not sync just the root crate. [XEN D-0010](../../../Xen/docs/decisions/0010-keys-input-identity-and-painted-editors.md) removes platform keys and per-kind callbacks from the engine contract, targets text input and extracts the composer. There are no compatibility re-exports.

| Before | After |
|---|---|
| `Render::activate`, `scroll`, `swipe` | `event(target, Event::Press)`, `Event::Scroll(by)`, `Event::Swipe { dx }` |
| `begin_drag`, `drag(point, released)`, `cancel_drag` | `Event::Drag(d)` with `d.phase` = `Start`, `Move`, `End` or `Cancel` |
| `editor() -> Option<&mut Editor>` | `editor() -> Option<(Self::Action, &mut Editor)>` |
| `edited(Edit)`, `Edit::Changed` | `event(target, Event::Input(input))`, `Input::Type`; other variant names unchanged |
| `keystroke(&KeyEvent, ModifiersState)`, `key_released` | `key(&Keystroke) -> bool`, `key_up(&Keystroke) -> bool` |
| `LogicalKey`, winit `NamedKey`, `ModifiersState` | `KeyValue`, XEN `NamedKey`, `Modifiers`; `modifiers_changed(Modifiers) -> bool` |
| `InputKind::TerminalDraft` / `TerminalDirect` | `InputKind::Draft` / `Direct`, painted by the consumer |
| `xen::terminal::{TerminalInput, Grid, Colors, Modes, Key}` | `xen_terminal::{TerminalInput, Grid, Colors, Modes, Key}` from `xen-terminal` |

## Files and order

### 1. Sync and wire the package

- `vendor/xen/Cargo.toml` and its source tree: bring in the matching workspace manifest and dependencies, `core/` (including `src/keyboard.rs` and `src/event.rs`), `src/`, `android/ime/`, `android/java/` and **`extensions/terminal/Cargo.toml` plus `extensions/terminal/src/lib.rs`**. The component is a member of the vendored XEN workspace, depends on its root engine and uses the workspace’s Unicode segmentation dependency. Retire the obsolete vendored `src/terminal.rs` in the sync. Keep any local vendor changes accounted for.
- Root `Cargo.toml`: keep `vendor/xen` excluded from Athena’s workspace members. In `[workspace.dependencies]` keep `xen = { package = "xen-ui", path = "vendor/xen" }` and add `xen-terminal = { path = "vendor/xen/extensions/terminal" }`.
- `crates/athena-ui/Cargo.toml`: add `xen-terminal.workspace = true` alongside `xen.workspace = true`, on both platforms. Refresh `Cargo.lock` through Cargo. Do not mix vendored and sibling engine types.

### 2. `crates/athena-ui/src/native.rs` — `impl Render for App`

Import `xen_terminal::Key as TermKey` instead of `xen::terminal::Key`. Keep `xen::Key` for navigation. Replace `Edit` with `xen::Input` and import `xen::{Event as UiEvent, DragPhase}` to avoid confusion with the diagnostics `Event`. Preserve `type Action = u64`.

**Editor identity.** Keep the existing `targets_open`, page, command mode, overlay, confirmation, field and live-session guards. Return the target with the editor, not just the editor. Allocate stable IDs for the ordinary field (including which `Field::Rename`), live draft and live direct stream. For example, reserve an ID range disjoint from `Actions::bind` and scroll areas 0/1/2, and keep IDs in the model for the lifetime of those targets. Do not bind a fresh ID on every `editor()` call, derive it from a mutable string value, or use a pointer. The following are sketches with proposed ID storage/helpers, not existing methods:

~~~rust
// Inside the existing live branch of editor(&mut self) -> Option<(u64, &mut Editor)>:
let e = live.editor(self.backend.is_computer())?;
let id = match e.kind {
    InputKind::Draft => self.live_draft_id,
    InputKind::Direct => self.live_direct_id,
    _ => return None,
};
return Some((id, e));
// Ordinary-field fallback, outside that branch:
// self.field.as_mut().map(|(_, e)| (self.field_id, e))
~~~

Move the old handler bodies to inherent `impl App` helpers or inline them. Keep `Actions::current` lookup and clone before `apply`; a stale press returns false. Route by the supplied input ID rather than reinterpreting a late notification as the current field. End the editor borrow before calling a handler.

~~~rust
fn event(&mut self, id: u64, event: UiEvent) -> bool {
    match event {
        UiEvent::Press => {
            let Some((_, a)) = self.actions.current.iter().find(|(i, _)| *i == id)
                else { return false };
            self.apply(a.clone());
            true
        }
        UiEvent::Scroll(by) => self.scroll(id, by),
        UiEvent::Swipe { dx } => self.swipe(id, dx),
        UiEvent::Drag(d) => match d.phase {
            DragPhase::Start => self.begin_drag(id, d.point),
            DragPhase::Move | DragPhase::End => {
                self.drag(d.point, d.phase == DragPhase::End);
                true
            }
            DragPhase::Cancel => { self.cancel_drag(); true }
        },
        UiEvent::Input(input) => {
            if self.editor().map(|(target, _)| target) != Some(id) { return false; }
            if id == self.field_id {
                self.handle_edit(input);
            } else if let Some(live) = &mut self.live {
                if let Err(e) = live.edited(input) { self.notices.post(e, Kind::Error); }
            }
            true
        }
        _ => false,
    }
}
~~~

`event` now defaults to false. Accepting `Start` captures the pointer; decline unrelated targets so press, scroll and swipe still work. Keep scrollbar and scale logic, including restoring the previous size on cancellation. `d.point` and captured `d.bounds` already include application zoom. Keep `focus_changed` and `native_ime`; the trait now has the same hooks everywhere, but overrides may remain platform-gated where their data is platform-specific. On desktop replace `keystroke` with `fn key(&mut self, stroke: &xen::Keystroke<'_>) -> bool { self.live_key(stroke) }`. No release or modifier override is required for the existing behavior.

### 3. `crates/athena-ui/src/native/actions.rs`

- `App::handle_edit` takes `Input`. Replace `Edit::Changed` with `Input::Type` and use `Input::{Submit, Cancel, Previous, Next, Complete, Blur, Dismiss}`. Preserve search filtering, history reset and traversal, completion, blur of Name/Rename and dismissal policy. `Action::Edit(Field, String)` is Athena’s own action; **do not rename it**.
- In `App::apply` keep the `Action::Scrollbar` page step on the inherent scroll helper (or dispatch `UiEvent::Scroll` if inlined). If storing IDs, assign them when opening/replacing fields here and in `App::go` and `App::sync_terminal`, not when temporarily taking the editor to paint it.

### 4. `crates/athena-ui/src/native/live.rs`

- `Live::composer` and `Live::open` use `xen_terminal::TerminalInput`; `Live::press` uses `xen_terminal::Modes`. In `Ui::mobile_input` and `Ui::live_screen` qualify `xen_terminal::Grid` and `xen_terminal::Colors` (there is also a local `Grid`). Keep `prepare`, `paint` and the component’s own `editor()`; only the **Render** method returns a tuple.
- `Live::edited` can remain a local helper taking `Input`; migrate the variant matches and tests in `one_enter_inserts_once_only_after_the_remote_echo` and `a_full_transport_retains_selection_and_sends_only_one_retry`. On `Type` read current state, never reinsert text. Keep a draft local until submission; preserve it on rejected sends. In direct mode keep `take_direct(application_cursor)` and send only nonempty output once. `Dismiss` hides the keyboard, not an implicit submit. The composer supplies its own placement; no second visible native field or extra `Editor::paint`.
- `App::live_key` and `Live::key` take `&xen::Keystroke<'_>` instead of two platform arguments. Call `live.key(stroke, self.backend.as_ref())`. Keep the existing Ctrl+Shift+E repeat guard, selection/clipboard, paging, control bytes, application-cursor sequences, Alt prefix and error notices. Use these translations in the existing match:

~~~rust
use xen::{KeyValue::*, NamedKey::*};
let key = stroke.key;
let mods = stroke.modifiers;
let (ctrl, shift) = (mods.control(), mods.shift());
// Ctrl+Shift+E: matches!(key, Character(c) if c.eq_ignore_ascii_case("e"))
// Character(c) fallback: stroke.text.unwrap_or(c).as_bytes().to_vec()
// Alt prefix: mods.alt(); repeat guard: !stroke.repeat
~~~

`NamedKey` is a non-exhaustive subset; unsupported names become `Unidentified`. Space is `Character(" ")`. Keep an unhandled fallback. Return false to let an active editor process the press, true for a consumed shortcut. Releases do not edit or navigate.

### 5. `crates/athena-ui/src/native/tests.rs`

Update `press` and every direct `app.activate(id)` to `app.event(id, UiEvent::Press)`, including Back, terminal toolbar and stale pairing actions. Convert `app.scroll` and `app.swipe` to their event forms. In `about_scrollbar_tracks_the_grip_and_releases_at_both_ends` exercise `UiEvent::Drag(xen::Drag { phase, point, bounds })` for start, move and end, retaining the original zoomed bounds. Exercise cancellation separately. For phone command, live keyboard, reveal and search tests, destructure `app.editor().unwrap()` into `(id, e)`, use `e` for text/selection/kind and replace `app.edited(Edit::Changed)` with `app.event(id, UiEvent::Input(Input::Type))` after the borrow ends. Likewise for Submit and Dismiss. Keep `is_none()` assertions; update kind assertions to `Draft` and `Direct`. A capture label is not an enum variant.

### 6. Android integration to retain

`crates/athena-android/src/lib.rs` (`android_main`, `xen::AndroidApp`, `athena_ui::native::android`) and `crates/athena-android/src/java.rs` (`Activity::ime`, `xen::Ime::new`) use retained APIs. No additional composer dependency in `crates/athena-android/Cargo.toml` is indicated. `android/app/build.gradle` includes `vendor/xen/android/java` and `android/app/src/main/java/ro/athena/MainActivity.java` extends `XenActivity`: ship the matching Java sources. Android does not yet deliver raw hardware key hooks or regained keyboard focus.

## Verification after migration

- [ ] From Athena: `cargo check -p athena-ui --all-targets`, `cargo test -p athena-ui`, `cargo check -p athena-android --target aarch64-linux-android` with the project toolchain; build the Android app including Java. Confirm both XEN dependencies resolve under `vendor/xen`.
- [ ] Test ordinary field vs live identity, stale input, search, history, completion, Back, swipe guards, scroll routing and zoomed drag cancellation. Verify a rejected draft, direct input once and no echo before remote output.
- [ ] In a real desktop window check press/repeat, shortcuts and editor fallback. On Android check ordinary selection handles and long press, painted touch staying in the scene, composition, paste, Shift+Enter, submit vs dismissal, direct control bytes, resize, rotation and return from background. Use test data; do not log input. A cross-build is not device verification.

## R3 — D-0011 / D-0012

2026-12-15 · Am verificat utilizările din surse. Nu am compilat Athena.

- [ ] **Butonul din `native/controls.rs`.** `surface` folosește `Button` și `ButtonStyle`, mutate din `xen` în `xen-kit`. Butonul va primi o temă; semnătura este în lucru. Așteaptă nota kitului înainte de a adăuga dependența din copia vendorizată sau compune controlul cu `on_press`, `Feedback` și `Scene::inert`. Verifică prin `cargo check -p athena-ui --all-targets`, apoi testează o singură activare la click și la Enter după Tab.
- [ ] **Zone blocate și dialoguri.** `native/window.rs` declară zone `on_scroll` și acțiuni pentru Back. `Scene::inert` blochează acum și rotița deasupra zonei protejate, nu doar apăsarea. Folosește-l pentru controale dezactivate. Pentru un strat modal peste pagină, folosește `Scene::modal` și declară Back în interior. Verifică derularea lângă control, nu prin el; cu dialogul deschis, verifică să nu ajungă la fundal nici rotița, nici Tab, nici Back.
- [ ] **Lățimea textului.** `Typeface::width` întoarce maximul liniilor prelucrate separat, fără fonturile de rezervă. `native/live.rs` și `native/terminal.rs` măsoară câte un caracter pentru grilă; păstrează calculul. Pentru titlurile din `native/controls.rs` verifică un exemplu cu două linii inegale: lățimea trebuie să fie maximul celor două măsurători individuale, nu suma.
- [ ] **Etichete și câmpuri.** `native.rs` înregistrează fonturi de rezervă. Alinierea, micșorarea și poziționarea cursorului în `Editor::paint` țin cont de avansurile lor, dar `Label::measure()` nu. Păstrează `bundled-font` activ implicit pentru Noto Sans și înregistrează fonturile înainte de măsurare. Unde lățimea trebuie să coincidă cu desenul (`native/controls.rs` și `native/terminal.rs`), folosește `measure_in` cu scena curentă. Verifică împărțirea pe rânduri, decuparea, selecția și cursorul cu text de test care combină litere latine și glife dintr-un font de rezervă.

## R3 — xen-kit final

2026-12-15 · Aceasta este nota kitului anunțată mai sus. Nu am compilat Athena.

- [ ] În dependențele comune adaugă `xen-kit = { path = "vendor/xen/kit" }`, iar în `crates/athena-ui/Cargo.toml` adaugă `xen-kit.workspace = true`. În `native/controls.rs` importă `Button` și `Theme` din `xen_kit`. `ButtonStyle` a fost eliminat. În `surface` păstrează identitatea și copilul existent; folosește `Button::new(id, child, &theme)`. Pentru o stare dezactivată folosește `.enabled(false)`; implicit butonul este activ.
- [ ] Derivă tema locală din tema aplicației. Pentru `fill != p.gold` mută vechiul `surface: fill` în `control: fill`, cu `hover: p.raised` și `pressed: p.selected`. Pentru `fill == p.gold` adaugă `.primary()`, cu `accent: p.gold`, `accent_hover: p.gold` și `accent_pressed: p.ok`. În ambele cazuri păstrează `focus: p.gold`, `disabled: p.raised` și `radius: 8.`. Verifică prin `cargo check -p athena-ui --all-targets`, apoi compară culorile în repaus, la trecerea cursorului, la apăsare și la focus prin Tab.
- [ ] D-0013: XEN a eliminat `Element::on_click`; pentru activare folosește `on_press`. Nu am găsit apeluri XEN de migrat în Athena.
- [ ] **Android — corecție la §6.** În XEN R3, tastele fizice și revenirea focusului sunt implementate, dar nu au fost încă verificate pe dispozitiv. Verifică o singură notificare la fiecare pierdere și revenire a focusului, tastele fizice în afara câmpului activ și, cu puntea nativă, Back prin activitate și introducerea în câmp fără dublare.

## R4 — Headless, regiuni descrise, suprafața kitului (D-0014, D-0015, D-0016)

2026-12-15 · Notă adăugată din XEN. Nu am compilat acest proiect cu XEN curent.

- [ ] **Nimic obligatoriu în motor.** `Scene::describe`, `Headless` și `Pointer` sunt adăugiri; API-ul existent din `xen` și `xen-scene` nu s-a schimbat în R4.
- [ ] **Temă (kit).** `Theme` are roluri noi: `background`, `border`, `selected`, `on_selected`, `selection`. Corespondența cu paleta din `native/controls.rs`: `background`→`background`, `card`→`surface`, `raised`→`control`, `line`→`border`, `selected`→`selected` (nu mai trece prin `pressed`), culoarea de selecție a textului→`selection`. Derivă tema cu `..Theme::dark()`; un literal complet se rupe la fiecare token nou.
- [ ] **Acțiuni de text, butoane de titlu și bară.** `Button::new(..).bare()` păstrează ținta, focusul, descrierea și blocarea la `enabled(false)` și nu pictează fundal; copilul citește `scene.feedback` și desenează sublinierea sau conturul. Acoperă grupurile din `native/controls.rs` (acțiuni de text) și butoanele din `native/window.rs` fără un control scris de mână.
- [ ] **Liste cu rânduri eterogene.** `List::new(..).row(|scene, row| ..)` fără `on_select` nu mai înregistrează țintă și nu pictează fundal pe rând; butoanele din rând rămân active. Pictorul primește `ListRow { index, bounds, selected, action }`. Potrivit pentru rândurile de dispozitive și permisiuni, cu limita că înălțimea rândului este încă unică.
- [ ] **Identități internate.** `Tabs::on_select` și `List::on_select` acceptă `FnMut(usize) -> A`, apelat o singură dată pe element vizibil, în ordine; internarea din `native.rs` poate fi făcută direct în mapper.
- [ ] **Nume pentru cititori și teste.** Comutatoarele, glisoarele și dialogurile nu pictează text: dă-le `.named("…")`. Butoanele doar cu pictogramă la fel.
- [ ] **Teste fără fereastră.** `xen::Headless::new(app, w, h)` rulează aplicația prin rezolvarea reală a intrării, cu ceas virtual; `click_on(Role::Button, "…")` țintește după rol și nume. Poate înlocui evenimentele construite de mână din `native/tests.rs`. Nu simulează IME și nu există pe Android.
- [ ] **Rămas în afara kitului în 0.2** (vezi D-0016 în XEN, lista „Recorded”): glisor cu cursor și țintă mai înaltă decât pista, câmp fără decor, file cu conținut propriu, comutator cu geometrie separată, popup ancorat nemodal, bară de derulare, zonă de derulare pentru conținut arbitrar, împachetarea paragrafelor. Până atunci rămân compuse direct pe `Scene`.

## R4 — Puntea de text Android cerută, nu construită (D-0017)

XEN construiește acum singur puntea IME din `AndroidApp`; aplicația doar o cere. Ghid: `docs/user/migrations/0002-d0017.md` din XEN.

- [ ] `crates/athena-ui/src/native.rs` (`fn native_ime(&mut self, redraw: Redraw) -> Option<xen::Ime>`): devine `fn native_ime(&self) -> bool { true }` pe Android; nu mai păstra activitatea în `App` pentru acest scop.
- [ ] `crates/athena-android/src/java.rs` (`xen::Ime::new(activity, move || redraw.request())`): șterge construcția punții. `java::Activity` rămâne doar dacă Athena o folosește și pentru altceva.
- [ ] `crates/athena-android/src/lib.rs` (`unsafe { java::Activity::from_raw(app.vm_as_ptr(), app.activity_as_ptr()) }`): nu mai este necesar pentru XEN.
- [ ] `xen::Ime` nu mai există în API; scoate orice import al lui.
- [ ] `run` întoarce acum eroare dacă puntea a fost cerută și activitatea nu extinde `dev.xen.ui.XenActivity` sau clasa nu este împachetată; tratează eroarea la pornire. `MainActivity extends XenActivity` și `minSdk = 30`, `compileSdk = 36` îndeplinesc deja cerințele de împachetare.
- [ ] `XenActivity.java` s-a schimbat (predarea focusului între câmpuri fără închiderea tastaturii; câmpul de parolă cere și `TYPE_TEXT_FLAG_NO_SUGGESTIONS`): resincronizează `vendor/xen/android/java`.

## R5 — Goo și componentele slime (D-0018)

Vechiul `Slime`/`SlimeState` din XEN desena doar dreptunghiuri rotunjite suprapuse; a fost scos. Slime-ul adevărat (cel din Peersus/`slime_switch.rs`) este acum în `xen-kit`, desenat cu primitiva `Scene::goo`.

- [ ] `crates/athena-ui/src/native.rs` (`marker: xen::SlimeState`, `switches: … xen::SlimeState`): `xen_kit::Drip` pentru marcaj, `xen_kit::PullState` pentru comutatoarele cu două părți.
- [ ] `crates/athena-ui/src/native/window.rs` (`xen::Slime::V1`): `xen_kit::Segments` (opțiuni etichetate + marcaj) sau `Drip::paint(scene, origin, target, ink, reduced)` dacă păstrezi desenul propriu al opțiunilor.
- [ ] `crates/athena-ui/src/native/controls.rs` (`xen::Slime::V2`): `xen_kit::PullSwitch::new(id, [a, b], second, &mut state, theme)`; pentru toate fazele întoarce direct `state.handle(&event, &mut second)`; activarea repetată este ignorată până la aterizare.
- [ ] `xen::Motion::Swallow` (`native/window.rs`, `experimental/athena-xen/src/main.rs`) → `xen::Motion::Stretch`; `Motion::Slime` → `Motion::Squeeze`.
- [ ] Diferențe față de `slime_switch.rs`, din cauza a ceea ce desenează motorul azi: literele nu se întind, nu se rotesc și nu devin translucide; conturul punctat al cuvântului nou este o dezvăluire progresivă; glisarea spre interior de 24 px este disponibilă în afara regiunilor de derulare.

