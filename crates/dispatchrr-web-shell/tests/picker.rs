//! Checks the picker. A picker is a button that opens a list of choices. These
//! tests run without a browser.

mod common;
#[path = "common/events.rs"]
mod events;
#[path = "common/gibberish.rs"]
mod gibberish;
#[path = "common/keys.rs"]
mod keys;
#[path = "common/listeners.rs"]
mod listeners;

use std::cell::RefCell;

use dioxus::core::{ElementId, Mutations};
use dioxus::prelude::*;
use dioxus_html::{
    PlatformEventData, SerializedFormData, SerializedHtmlEventConverter, SerializedKeyboardData,
    SerializedMouseData, set_event_converter,
};
use dispatchrr_core::TextFile;
use dispatchrr_web_shell::frame::show_frame;
use dispatchrr_web_shell::picker::{Choice, Picker};
use dispatchrr_web_shell::words::{TEXT_FILES, Words};

use common::use_settings;
use events::{click, control, send};
use gibberish::untranslated_text;
use keys::{focus, press};
use listeners::element_that_listens_for;

thread_local! {
    static PICKED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone)]
struct List {
    files: Vec<TextFile>,
    choices: Vec<Choice>,
    picked: Option<String>,
}

fn page() -> Element {
    let List { files, .. } = use_context();
    let words = Words::new(&files, &["en-GB".to_owned()])?;
    use_context_provider(|| words);
    show_frame(form, &[], "", use_settings())
}

fn form() -> Element {
    let List {
        choices, picked, ..
    } = use_context();
    let mut picked = use_signal(|| picked);

    rsx! {
        Picker {
            id: "kept-at",
            name: "[Kept at]",
            find: "[Find a place]",
            more: |count| Ok(format!("[Show more places, {count} left]")),
            nothing_matches: "[No place matches.]",
            choices,
            picked: picked(),
            on_pick: move |value: String| {
                PICKED.with_borrow_mut(|all| all.push(value.clone()));
                picked.set(Some(value));
            },
        }
        Picker {
            id: "road",
            name: "[Road]",
            find: "[Find a road]",
            more: |count| Ok(format!("[Show more roads, {count} left]")),
            nothing_matches: "[No road matches.]",
            choices: numbered(2),
            picked: None,
            on_pick: |_| {},
        }
    }
}

struct Screen {
    page: VirtualDom,
    // These are all the changes to the page, from the newest to the oldest.
    changes: Mutations,
}

impl Screen {
    fn open(choices: Vec<Choice>, picked: Option<&str>) -> Self {
        Self::open_in(TEXT_FILES, choices, picked)
    }

    fn open_in(files: &[TextFile], choices: Vec<Choice>, picked: Option<&str>) -> Self {
        set_event_converter(Box::new(SerializedHtmlEventConverter));
        let list = List {
            files: files.to_vec(),
            choices,
            picked: picked.map(str::to_owned),
        };
        let mut page = VirtualDom::new(page).with_root_context(list);
        let changes = page.rebuild_to_vec();
        Self { page, changes }
    }

    fn control(&self, name: &str) -> Option<ElementId> {
        control(name, &self.changes)
    }

    // Returns the frame, which surrounds every view of the page.
    fn frame(&self) -> Option<ElementId> {
        element_that_listens_for("focusin", &self.changes)
    }

    fn click(&mut self, control: &str) {
        self.send(self.control(control), click);
    }

    fn focus(&mut self, control: &str) {
        self.send(self.control(control), focus);
    }

    fn press(&mut self, control: &str, key: Key) {
        self.send(self.control(control), |page, id| {
            press(page, id, key, false);
        });
    }

    // Sends an event to a part of the page. Then draws the page again.
    fn send(&mut self, part: Option<ElementId>, event: impl FnOnce(&VirtualDom, ElementId)) {
        assert!(part.is_some(), "This part was never on the page.");

        if let Some(id) = part {
            event(&self.page, id);
        }

        let changes = self.page.render_immediate_to_vec().edits;
        self.changes.edits.splice(0..0, changes);
    }

    fn type_text(&mut self, text: &str) {
        let data = SerializedFormData::new(text.to_owned(), Vec::new());
        let data = PlatformEventData::new(Box::new(data));
        self.send(self.control(FIELD), |page, id| {
            send(page, id, "input", data);
        });
    }

    fn html(&self) -> String {
        // Fluent puts these two marks around a value. People cannot see them.
        dioxus_ssr::render(&self.page).replace(['\u{2068}', '\u{2069}'], "")
    }

    // Returns the HTML of each choice in the open list.
    fn rows(&self) -> Vec<String> {
        let page = self.html();
        let rows = page
            .split("<li ")
            .filter(|row| row.contains("role=\"option\""));
        rows.map(str::to_owned).collect()
    }

    fn labels(&self) -> Vec<String> {
        let rows = self.rows();
        let labels = rows.iter().map(|row| text_between(row, ">", '<'));
        labels.collect()
    }

    // Returns the label of the choice that the Enter key picks. Checks that a
    // screen reader announces the same choice.
    fn active(&self) -> String {
        let rows = self.rows();
        let page = self.html();
        let is_active = |row: &&String| row.contains("data-active=true");
        assert_eq!(rows.iter().filter(is_active).count(), 1, "{page}");
        let row = rows.iter().find(is_active).cloned().unwrap_or_default();
        let id = text_between(&row, r#"id=""#, '"');
        let same_id = page.matches(&format!(r#" id="{id}""#)).count();
        assert_eq!(same_id, 1, "Each choice needs its own id.");
        let link = format!(r#"aria-activedescendant="{id}""#);
        assert_eq!(page.matches(&link).count(), 1, "{page}");
        text_between(&row, ">", '<')
    }

    fn is_open(&self) -> bool {
        self.html().contains("role=\"listbox\"")
    }

    // Returns the text that a person sees below the choices. If this text
    // changes, screen readers announce it.
    fn text_below(&self) -> String {
        let page = self.html();
        let start = r#"role="status" data-announce="""#;
        assert!(page.contains(start), "{page}");
        let (_, rest) = page.split_once(start).unwrap_or_default();
        let (below, _) = rest.split_once("</div>").unwrap_or_default();

        if below.contains("data-hidden=true") {
            return String::new();
        }

        let text = below.split('<').filter_map(|part| part.split_once('>'));
        text.map(|(_, text)| text).collect()
    }
}

const BUTTON: &str = "kept-at";
const FIELD: &str = "kept-at-field";
const SHOW_MORE: &str = "kept-at-show-more";

fn text_between(html: &str, start: &str, end: char) -> String {
    let (_, rest) = html.split_once(start).unwrap_or_default();
    let (text, _) = rest.split_once(end).unwrap_or_default();
    text.to_owned()
}

fn numbered(count: usize) -> Vec<Choice> {
    (1..=count)
        .map(|number| choice(&format!("Shelf {number}")))
        .collect()
}

fn choice(label: &str) -> Choice {
    Choice {
        value: label.to_lowercase().replace(' ', "-"),
        label: label.to_owned(),
    }
}

#[test]
fn the_button_shows_its_name_and_the_picked_choice() {
    let button = |picked| {
        let page = Screen::open(numbered(3), picked).html();
        let (_, button) = page.split_once(r#"class="picker-button""#).unwrap();
        button.split_once("</button>").unwrap().0.to_owned()
    };

    let nothing_picked = button(None);
    assert!(
        nothing_picked.contains("[Kept at]</span> "),
        "{nothing_picked}"
    );
    assert!(nothing_picked.contains(">Choose…<"), "{nothing_picked}");
    assert!(
        nothing_picked.contains(r#"aria-haspopup="dialog""#),
        "{nothing_picked}"
    );
    assert!(
        nothing_picked.contains("aria-expanded=false"),
        "{nothing_picked}"
    );
    assert!(
        !nothing_picked.contains("aria-controls"),
        "{nothing_picked}"
    );

    let picked = button(Some("shelf-2"));
    assert!(picked.contains(">Shelf 2<"), "{picked}");
    assert!(!picked.contains("Choose…"), "{picked}");
}

#[test]
fn the_button_shows_a_value_that_is_not_in_the_list() {
    let page = Screen::open(numbered(3), Some("attic")).html();
    assert!(
        page.contains(r#"<span class="picked">attic</span>"#),
        "{page}"
    );
}

#[test]
fn the_button_opens_and_closes_the_list() {
    let mut screen = Screen::open(numbered(3), None);
    assert!(!screen.is_open());

    screen.click(BUTTON);
    assert_eq!(screen.labels(), ["Shelf 1", "Shelf 2", "Shelf 3"]);
    let page = screen.html();
    assert!(
        page.contains(r#"aria-expanded=true aria-controls="kept-at""#),
        "{page}"
    );
    assert!(
        page.contains(r#"<div id="kept-at" class="picker-popup" role="dialog""#),
        "{page}"
    );
    assert!(page.contains(r#"aria-label="[Kept at]""#), "{page}");

    screen.click(BUTTON);
    assert!(!screen.is_open());
}

#[test]
fn a_click_picks_a_choice_and_closes_the_list() {
    let mut screen = Screen::open(numbered(3), Some("shelf-1"));
    screen.click(BUTTON);
    screen.click("kept-at-shelf-3");
    assert_eq!(PICKED.take(), ["shelf-3"]);
    assert!(!screen.is_open());
    let page = screen.html();
    assert!(
        page.contains(r#"<span class="picked">Shelf 3</span>"#),
        "{page}"
    );

    screen.click(BUTTON);
    let selected: Vec<_> = screen
        .rows()
        .iter()
        .map(|row| row.contains("aria-selected=true"))
        .collect();
    assert_eq!(selected, [false, false, true]);
}

#[test]
fn the_keys_move_and_stop_at_both_ends() {
    let mut screen = Screen::open(numbered(8), Some("shelf-7"));
    screen.click(BUTTON);
    assert_eq!(screen.active(), "Shelf 7");

    let steps = [
        (Key::ArrowDown, "Shelf 8"),
        (Key::ArrowDown, "Shelf 8"),
        (Key::ArrowUp, "Shelf 7"),
        (Key::PageUp, "Shelf 2"),
        (Key::ArrowUp, "Shelf 1"),
        (Key::ArrowUp, "Shelf 1"),
        (Key::PageDown, "Shelf 6"),
        (Key::PageDown, "Shelf 8"),
        (Key::Home, "Shelf 1"),
        (Key::PageUp, "Shelf 1"),
        (Key::End, "Shelf 8"),
    ];

    for (key, label) in steps {
        screen.press("kept-at-shelf-1", key);
        assert_eq!(screen.active(), label);
    }

    screen.press("kept-at-shelf-1", Key::Character("x".to_owned()));
    assert!(screen.is_open());
    assert_eq!(PICKED.take(), [""; 0]);
}

#[test]
fn enter_and_space_pick_the_active_choice() {
    for key in [Key::Enter, Key::Character(" ".to_owned())] {
        let mut screen = Screen::open(numbered(12), None);
        screen.click(BUTTON);
        screen.press("kept-at-shelf-1", Key::ArrowDown);
        screen.press("kept-at-shelf-1", key);
        assert_eq!(PICKED.take(), ["shelf-2"]);
        assert!(!screen.is_open());
    }
}

// A person may still hold down the key that opened the list.
#[test]
fn a_key_that_stays_down_picks_nothing() {
    for key in [Key::Enter, Key::Character(" ".to_owned())] {
        let mut screen = Screen::open(numbered(3), None);
        screen.click(BUTTON);
        let choice = screen.control("kept-at-shelf-1");
        screen.send(choice, |page, id| press(page, id, key, true));
        assert_eq!(PICKED.take(), [""; 0]);
        assert!(screen.is_open());
    }
}

#[test]
fn the_list_closes_without_a_choice() {
    let ways_to_close: [fn(&mut Screen); 4] = [
        |screen| screen.press(BUTTON, Key::Escape),
        |screen| screen.press("kept-at-shelf-1", Key::Escape),
        |screen| screen.send(screen.frame(), focus),
        |screen| screen.send(screen.frame(), click),
    ];

    for close in ways_to_close {
        let mut screen = Screen::open(numbered(3), None);
        screen.click(BUTTON);
        screen.focus("kept-at-shelf-1");
        screen.press("kept-at-shelf-1", Key::Tab);
        assert!(screen.is_open());

        close(&mut screen);
        assert!(!screen.is_open());
    }

    assert_eq!(PICKED.take(), [""; 0]);
}

#[test]
fn only_one_list_is_open_at_a_time() {
    let mut screen = Screen::open(numbered(3), None);
    screen.click(BUTTON);
    screen.click("road");
    assert_eq!(screen.labels(), ["Shelf 1", "Shelf 2"]);

    screen.focus(BUTTON);
    assert!(!screen.is_open());
}

#[test]
fn enter_and_escape_belong_to_a_character_that_needs_several_keys() {
    let mut screen = Screen::open(numbered(13), None);
    screen.click(BUTTON);

    for (key, code) in [(Key::Enter, Code::Enter), (Key::Escape, Code::Escape)] {
        let (place, no_keys) = (Location::Standard, Modifiers::empty());
        let data = SerializedKeyboardData::new(key, code, place, false, no_keys, true);
        let data = PlatformEventData::new(Box::new(data));
        screen.send(screen.control(FIELD), |page, id| {
            send(page, id, "keydown", data);
        });
        assert_eq!(PICKED.take(), [""; 0]);
        assert!(screen.is_open());
    }
}

#[test]
fn a_search_puts_the_best_match_above_the_picked_choice() {
    let mut screen = Screen::open(numbered(1_250), Some("shelf-999"));
    screen.click(BUTTON);
    screen.type_text("9");
    assert_eq!(screen.active(), "Shelf 9");
    screen.press(FIELD, Key::Enter);
    assert_eq!(PICKED.take(), ["shelf-9"]);
}

#[test]
fn a_text_field_keeps_the_keys_for_typing() {
    let mut screen = Screen::open(numbered(13), None);
    screen.click(BUTTON);
    screen.press(FIELD, Key::ArrowDown);

    for key in [Key::Character(" ".to_owned()), Key::Home, Key::End] {
        screen.press(FIELD, key);
        assert_eq!(screen.active(), "Shelf 2");
    }

    assert!(screen.is_open());
    screen.press(FIELD, Key::Enter);
    assert_eq!(PICKED.take(), ["shelf-2"]);
}

#[test]
fn a_list_of_more_than_12_choices_has_a_field_that_finds_choices() {
    let mut short = Screen::open(numbered(12), None);
    short.click(BUTTON);
    assert!(!short.html().contains("<input"), "{}", short.html());

    let mut choices = numbered(12);
    choices.push(choice("Attic"));
    let mut long = Screen::open(choices, None);
    long.click(BUTTON);
    let page = long.html();
    assert!(page.contains(r#"aria-label="[Find a place]""#), "{page}");
    assert!(page.contains(r#"placeholder="Find…""#), "{page}");
    long.press(FIELD, Key::ArrowDown);

    long.type_text("att");
    assert_eq!(long.labels(), ["Attic"]);
    assert_eq!(long.active(), "Attic");
    long.press(FIELD, Key::Enter);
    assert_eq!(PICKED.take(), ["attic"]);

    long.click(BUTTON);
    assert_eq!(long.labels().len(), 13, "The field should be empty again.");
}

#[test]
fn a_search_without_a_match_says_so_and_enter_picks_nothing() {
    let mut screen = Screen::open(numbered(13), None);
    screen.click(BUTTON);
    assert_eq!(screen.text_below(), "");

    screen.type_text("caboose");
    assert_eq!(screen.text_below(), "[No place matches.]");
    assert_eq!(screen.labels(), [""; 0]);
    let page = screen.html();
    assert!(!page.contains("aria-activedescendant"), "{page}");

    screen.press(FIELD, Key::ArrowDown);
    screen.press(FIELD, Key::Enter);
    assert_eq!(PICKED.take(), [""; 0]);
    assert!(screen.is_open());
}

#[test]
fn a_very_long_list_draws_50_choices_and_has_a_button_for_more() {
    let mut full = Screen::open(numbered(50), None);
    full.click(BUTTON);
    assert_eq!((full.labels().len(), full.text_below().as_str()), (50, ""));

    let mut long = Screen::open(numbered(1_250), None);
    long.click(BUTTON);
    assert_eq!(long.labels().len(), 50);
    assert_eq!(long.text_below(), "[Show more places, 1200 left]");

    long.type_text("125");
    assert_eq!(long.labels()[0], "Shelf 125");
    assert_eq!(long.text_below(), "");
}

#[test]
fn a_picked_choice_that_would_not_fit_moves_to_the_top() {
    let mut fits = Screen::open(numbered(60), Some("shelf-50"));
    fits.click(BUTTON);
    assert_eq!(fits.labels()[0], "Shelf 1");
    assert_eq!(fits.active(), "Shelf 50");

    let mut last = Screen::open(numbered(60), Some("shelf-51"));
    last.click(BUTTON);
    assert_eq!(last.labels()[..2], ["Shelf 51", "Shelf 1"]);
    assert_eq!(last.labels().len(), 50);
    assert_eq!(last.active(), "Shelf 51");
    last.type_text(" ");
    assert_eq!(last.labels()[0], "Shelf 51");
}

#[test]
fn the_button_below_the_list_adds_50_choices_at_a_time() {
    let mut screen = Screen::open(numbered(130), None);
    screen.click(BUTTON);

    screen.click(SHOW_MORE);
    assert_eq!(screen.labels().len(), 100);
    assert_eq!(screen.active(), "Shelf 51");
    assert_eq!(screen.text_below(), "[Show more places, 30 left]");
    screen.press(FIELD, Key::PageDown);
    assert_eq!(screen.active(), "Shelf 56");

    screen.click(SHOW_MORE);
    assert_eq!(screen.labels().len(), 130);
    assert_eq!(screen.active(), "Shelf 101");
    assert_eq!(screen.text_below(), "");

    // If the button were gone, a double click would also click on a choice.
    let page = screen.html();
    let (_, hidden) = page.split_once("data-hidden=true").unwrap_or_default();
    assert!(hidden.contains(">[Show more places, 30 left]<"), "{page}");

    screen.press(FIELD, Key::Enter);
    assert_eq!(PICKED.take(), ["shelf-101"]);
}

#[test]
fn a_new_search_draws_50_choices_again() {
    let mut screen = Screen::open(numbered(130), None);
    screen.click(BUTTON);
    screen.click(SHOW_MORE);
    screen.type_text("shelf");
    assert_eq!(screen.labels().len(), 50);
    assert_eq!(screen.active(), "Shelf 1");
    assert_eq!(screen.text_below(), "[Show more places, 80 left]");
}

#[test]
fn the_picked_choice_stays_at_the_top_when_more_choices_appear() {
    let mut screen = Screen::open(numbered(120), Some("shelf-70"));
    screen.click(BUTTON);
    let before = screen.labels();
    screen.click(SHOW_MORE);
    let after = screen.labels();
    assert_eq!(after[..50], before);
    assert_eq!((after[0].as_str(), after.len()), ("Shelf 70", 100));
    assert_eq!(screen.active(), "Shelf 50");
}

#[test]
fn keys_on_the_button_below_the_list_never_pick_a_choice() {
    let mut screen = Screen::open(numbered(60), None);
    screen.click(BUTTON);

    for key in [Key::Enter, Key::ArrowDown] {
        screen.press(SHOW_MORE, key);
        assert_eq!(screen.active(), "Shelf 1");
    }

    assert_eq!(PICKED.take(), [""; 0]);

    screen.press(SHOW_MORE, Key::Escape);
    assert!(!screen.is_open());
}

#[test]
fn the_mouse_does_not_move_the_focus_to_the_button_below_the_list() {
    let mut screen = Screen::open(numbered(60), None);
    screen.click(BUTTON);
    screen.send(screen.control(SHOW_MORE), |page, id| {
        let data = PlatformEventData::new(Box::new(SerializedMouseData::default()));
        assert!(!send(page, id, "mousedown", data));
    });
}

// If a translation is missing, the page shows gibberish in square brackets. The
// made-up names in this test have square brackets too.
#[test]
fn every_word_of_a_picker_comes_from_a_text_file() {
    let klingon = TextFile {
        language: "tlh",
        ..TEXT_FILES[0]
    };
    let mut many = numbered(60);

    for choice in &mut many {
        choice.label = format!("[{}]", choice.label);
    }

    let mut short = Screen::open_in(&[klingon], vec![choice("[Shelf]")], None);
    short.click(BUTTON);
    let mut long = Screen::open_in(&[klingon], many, None);
    long.click(BUTTON);
    let long_page = long.html();
    long.type_text("[caboose]");

    for page in [short.html(), long_page, long.html()] {
        assert!(page.contains("[Kept at]"), "{page}");
        assert_eq!(untranslated_text(&page), [""; 0]);
    }
}
