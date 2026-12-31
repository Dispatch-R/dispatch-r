//! Checks the parts of a form. These tests run without a browser.

#[path = "common/events.rs"]
mod events;
#[path = "common/gibberish.rs"]
mod gibberish;
#[path = "common/listeners.rs"]
mod listeners;
#[path = "form/option_group.rs"]
mod option_group;
#[path = "form/suggestions.rs"]
mod suggestions;

use std::cell::RefCell;
use std::rc::Rc;

use dioxus::core::ElementId;
use dioxus::prelude::*;
use dioxus_html::{
    PlatformEventData, SerializedFormData, SerializedHtmlEventConverter, set_event_converter,
};
use dispatchrr_core::TextFile;
use dispatchrr_web_shell::form::{Form, Problem, SaveTask, TextField, TextKind};
use dispatchrr_web_shell::words::{TEXT_FILES, Words};
use tokio::sync::oneshot::{Sender, channel};

use events::{click, control, send};
use gibberish::untranslated_text;
use listeners::element_that_listens_for;

type SaveResult = Result<(), Vec<Problem>>;

/// Records each save and each click on Cancel. Each save keeps running until
/// the test gives it a result.
#[derive(Clone, Default)]
struct Calls {
    saves: Rc<RefCell<Vec<Sender<SaveResult>>>>,
    cancels: Rc<RefCell<usize>>,
}

#[component]
fn Page() -> Element {
    let words: Words = use_context();
    use_context_provider(|| words);
    let calls: Calls = use_context();
    let cancels = Rc::clone(&calls.cancels);
    let save = move |()| -> SaveTask {
        let (sender, receiver) = channel();
        calls.saves.borrow_mut().push(sender);
        Box::pin(async move { receiver.await.unwrap_or(Ok(())) })
    };

    rsx! {
        Form { save, on_cancel: move |()| *cancels.borrow_mut() += 1, Fields {} }
    }
}

#[component]
fn Fields() -> Element {
    rsx! {
        TextField {
            name: "road",
            label: "[Road]",
            example: "[ATSF...]",
            text: use_signal(String::new),
        }
        TextField {
            name: "length",
            label: "[Length]",
            example: "[50...]",
            kind: TextKind::Number,
            text: use_signal(String::new),
        }
        TextField {
            name: "note",
            label: "[Description]",
            example: "[Heritage unit...]",
            kind: TextKind::Lines,
            text: use_signal(String::new),
        }
    }
}

struct Screen {
    page: VirtualDom,
    calls: Calls,
    form: ElementId,
    cancel: ElementId,
    road: ElementId,
}

impl Screen {
    fn open() -> Self {
        let words = Words::new(TEXT_FILES, &["en-US".to_owned()]);
        assert!(words.is_ok(), "{words:?}");
        let calls = Calls::default();
        let page = VirtualDom::new(Page).with_root_context(calls.clone());
        let mut page = words.into_iter().fold(page, VirtualDom::with_root_context);

        set_event_converter(Box::new(SerializedHtmlEventConverter));
        let changes = page.rebuild_to_vec();
        let road = control("road", &changes);
        let form = element_that_listens_for("submit", &changes);
        let cancel = element_that_listens_for("click", &changes);
        assert!(
            form.is_some() && cancel.is_some() && road.is_some(),
            "{changes:?}"
        );

        Self {
            page,
            calls,
            form: form.unwrap_or_default(),
            cancel: cancel.unwrap_or_default(),
            road: road.unwrap_or_default(),
        }
    }

    fn html(&self) -> String {
        dioxus_ssr::render(&self.page)
    }

    /// Finds the HTML tag that has this text in it.
    fn tag_with(&self, text: &str) -> String {
        let page = self.html();
        let tag = page.split('<').find(|tag| tag.contains(text));
        tag.unwrap_or_default().to_owned()
    }

    /// Draws the page again after an event. Returns the changes to the page.
    fn draw(&mut self) -> String {
        format!("{:?}", self.page.render_immediate_to_vec())
    }

    /// Sends the same event that a browser sends when a person clicks Save or
    /// presses Enter.
    fn save(&mut self) -> String {
        let loads_again = send(&self.page, self.form, "submit", form_data(""));
        assert!(!loads_again, "The browser would load the page again.");
        self.draw()
    }

    fn cancel(&mut self) {
        click(&self.page, self.cancel);
        self.draw();
    }

    fn type_road(&mut self, text: &str) {
        send(&self.page, self.road, "input", form_data(text));
        self.draw();
    }

    fn count_saves(&self) -> usize {
        self.calls.saves.borrow().len()
    }

    /// Ends the newest save with this result.
    async fn finish_save(&mut self, result: SaveResult) -> String {
        let sender = self.calls.saves.borrow_mut().pop();
        let was_sent = sender.is_some_and(|sender| sender.send(result).is_ok());
        assert!(was_sent, "no save is running");
        self.page.wait_for_work().await;
        self.draw()
    }
}

fn form_data(text: &str) -> PlatformEventData {
    let data = SerializedFormData::new(text.to_owned(), Vec::new());
    PlatformEventData::new(Box::new(data))
}

fn problem(field: Option<&'static str>, text: &str) -> Problem {
    Problem {
        field,
        text: text.to_owned(),
    }
}

#[track_caller]
fn assert_has(tag: &str, wanted: &[&str], unwanted: &[&str]) {
    for text in wanted {
        assert!(tag.contains(text), "{text} is missing: {tag}");
    }

    for text in unwanted {
        assert!(!tag.contains(text), "{text} is there: {tag}");
    }
}

#[test]
fn a_text_field_has_a_label_and_an_example() {
    let screen = Screen::open();
    assert_has(&screen.html(), &[r#"for="road">[Road]</label>"#], &[]);
    let unwanted = ["inputmode", "aria-invalid", "aria-describedby"];
    let road = screen.tag_with(r#"id="road""#);
    assert_has(&road, &["input", r#"placeholder="[ATSF...]""#], &unwanted);

    let length = screen.tag_with(r#"id="length""#);
    assert_has(&length, &[r#"inputmode="decimal""#], &[]);
    let note = screen.tag_with(r#"id="note""#);
    assert_has(&note, &["textarea", "[Heritage unit...]"], &unwanted);
}

#[tokio::test]
async fn a_refused_save_marks_each_wrong_field_and_keeps_the_text() {
    let mut screen = Screen::open();
    screen.type_road("ATSFX");
    screen.save();
    let problems = [
        problem(Some("note"), "[Too long.]"),
        problem(Some("road"), "[No such road.]"),
        problem(Some("note"), "[Too odd.]"),
    ];
    screen.finish_save(Err(problems.to_vec())).await;

    let road = screen.tag_with(r#"id="road""#);
    let wanted = [
        r#"value="ATSFX""#,
        r#"aria-invalid="true""#,
        r#"aria-describedby="road-problems""#,
    ];
    assert_has(&road, &wanted, &[]);
    let note = screen.tag_with(r#"id="note""#);
    let reasons = r#"aria-describedby="note-problems""#;
    assert_has(&note, &[r#"aria-invalid="true""#, reasons], &[]);
    let length = screen.tag_with(r#"id="length""#);
    assert_has(&length, &[], &["aria-invalid", "aria-describedby"]);

    // All the reasons are above the fields.
    let page = screen.html();
    let (list, _) = page.split_once(r#"class="form-fields""#).unwrap();
    let (_, road) = list.split_once(r##"href="#road""##).unwrap();
    let (road, _) = road.split_once("</li>").unwrap();
    assert_has(road, &["[No such road.]"], &[]);

    // Each wrong field also shows why its value was refused.
    let (_, road) = page.split_once(r#"id="road-problems""#).unwrap();
    let (road, _) = road.split_once("</div>").unwrap();
    assert_has(road, &["[No such road.]"], &["[Too long.]"]);
    let (_, note) = page.split_once(r#"id="note-problems""#).unwrap();
    let (note, _) = note.split_once("</div>").unwrap();
    assert_has(note, &["[Too long.]", "[Too odd.]"], &["[No such road.]"]);
}

#[tokio::test]
async fn a_save_that_works_takes_the_old_messages_away() {
    let mut screen = Screen::open();
    screen.save();
    let lost = problem(None, "[No connection.]");
    screen.finish_save(Err(vec![lost])).await;
    let unwanted = ["aria-invalid", "href=\"#"];
    assert_has(&screen.html(), &["[No connection.]"], &unwanted);

    // The message is still there. If the form removed it now, the Save button
    // would move while the person taps it.
    screen.save();
    assert_has(&screen.html(), &["[No connection.]"], &[]);
    screen.finish_save(Ok(())).await;
    assert_has(&screen.html(), &[], &["[No connection.]"]);
}

// Screen readers announce a message only if the page changes.
#[tokio::test]
async fn a_second_failed_save_draws_the_same_message_again() {
    let mut screen = Screen::open();

    for _ in 0..2 {
        let changes = screen.save();
        assert_has(&changes, &["aria-disabled"], &["[No connection.]"]);
        let lost = problem(None, "[No connection.]");
        let changes = screen.finish_save(Err(vec![lost])).await;
        assert_has(&changes, &["[No connection.]"], &[]);
    }
}

#[tokio::test]
async fn a_save_that_fails_without_a_reason_shows_a_message() {
    let mut screen = Screen::open();
    screen.save();
    screen.finish_save(Err(Vec::new())).await;
    assert_has(&screen.html(), &["Your changes were not saved."], &[]);
    let button = screen.tag_with("save-button");
    assert_has(&button, &["aria-disabled=false"], &[]);
}

#[tokio::test]
async fn a_second_click_on_save_does_nothing_until_the_save_ends() {
    let mut screen = Screen::open();
    let states = |screen: &Screen| {
        ["save-button", "cancel-button"].map(|class| {
            let tag = screen.tag_with(class);
            tag.contains("aria-disabled=true")
        })
    };
    assert_eq!(states(&screen), [false, false]);

    screen.save();
    screen.save();
    screen.cancel();
    assert_eq!(screen.count_saves(), 1);
    assert_eq!(*screen.calls.cancels.borrow(), 0);
    assert_eq!(states(&screen), [true, true]);
    assert_has(&screen.html(), &["Saving…"], &[]);

    let lost = problem(None, "[No connection.]");
    screen.finish_save(Err(vec![lost])).await;
    assert_eq!(states(&screen), [false, false]);
    assert_has(&screen.html(), &[], &["Saving…"]);
    screen.cancel();
    assert_eq!(*screen.calls.cancels.borrow(), 1);
    screen.save();
    assert_eq!(screen.count_saves(), 1);
}

// The test asks for English but loads only a Klingon text file. Dispatch-R then
// shows each message as gibberish in brackets.
#[test]
fn every_word_of_a_form_comes_from_the_translation_files() {
    let klingon = TextFile {
        language: "tlh",
        ..TEXT_FILES[0]
    };
    let words = Words::new(&[klingon], &[]).unwrap();
    let mut page = VirtualDom::new(Page)
        .with_root_context(Calls::default())
        .with_root_context(words);
    page.rebuild_in_place();
    let page = dioxus_ssr::render(&page);
    assert!(page.contains("[Road]"), "{page}");
    assert_eq!(untranslated_text(&page), [""; 0]);
}
