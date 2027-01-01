//! Connects Dispatch-R's page to the browser. The page asks the browser for the
//! web address, the languages that the person reads, and the colors that the
//! person prefers. The page also downloads files through the browser.

use std::fmt;
use std::pin::Pin;

use dioxus::CapturedError;
use dioxus::core::{anyhow, queue_effect};
use dioxus::prelude::*;
use dispatchrr_core::TextFile;
use gloo_net::http::Request;
use web_sys::js_sys::Intl::{
    DateTimeFormatOptions, DayFormat, MonthFormat, NumericFormat, WeekdayFormat,
};
use web_sys::js_sys::{Date, Function, Number, TryFromIntError};
use web_sys::wasm_bindgen::JsCast;
use web_sys::wasm_bindgen::prelude::Closure;
use web_sys::{AbortController, FocusOptions, HtmlElement, MediaQueryList, Storage};

use crate::backup_message::Backups;
use crate::frame::{Job, STYLE_SHEET, show_frame};
use crate::looks::{LOOK_SETTING, Look, find_look};
use crate::settings::{Settings, THEME_SETTING, Theme, saved_as};
use crate::words::Words;

// On a screen of this size, the top bar has room for a short text. On a phone
// held sideways, large text could make the bar so tall that it hides the page.
const WIDE_BAR: &str = "(min-width: 43.75em) and (min-height: 30em)";

/// Reads the web address and draws the matching view in the reader's language.
/// Call this function once, in the page's root component. The CSS in
/// `style_sheet` puts the parts of each job's screen in their places.
///
/// # Errors
///
/// The text comes from translation files. If one of the files has a mistake in
/// it, this function returns a
/// [`TextFileError`](dispatchrr_core::TextFileError). If a message is missing
/// from the files, this function returns a
/// [`MessageError`](dispatchrr_core::MessageError).
pub fn show_page(
    files: &[TextFile],
    style_sheet: &str,
    looks: &'static [Look],
    home: fn() -> Element,
    jobs: &[Job],
) -> Element {
    let words = use_hook(|| Words::new(files, &browser_languages()))?;
    set_page_language(&words);
    let settings = Settings {
        looks,
        look: use_look(looks),
        theme: use_theme(),
        save,
    };
    use_context_provider(|| words);
    keep_focus_in_sight();
    let fragment = use_fragment();
    let backups = try_use_context::<Backups>();
    let has_wide_bar = use_media(WIDE_BAR);
    use_effect(move || {
        if let Some(backups) = backups {
            backups.set_has_wide_bar(has_wide_bar());
        }
    });
    // `document::Style` puts the CSS on the page once and ignores later
    // changes. When a person picks another look, `use_look` replaces the CSS.
    let look_style_sheet = use_hook(|| {
        let look = find_look(looks, Some(*settings.look.peek()));
        look.map_or("", |look| look.style_sheet)
    });
    let frame = show_frame(home, jobs, &fragment(), settings)?;

    rsx! {
        document::Style { {STYLE_SHEET} }
        document::Style { {style_sheet} }
        document::Style { id: "look", {look_style_sheet} }
        {frame}
    }
}

// Stores the end of the web address, such as `#home`. The page uses it to
// choose which view to draw. Links and the Back button change the address, and
// the page then draws another view.
fn use_fragment() -> Signal<String> {
    let mut fragment = use_signal(current_fragment);
    let backups = try_use_context::<Backups>();
    let follow = use_callback(move |()| {
        fragment.set(current_fragment());

        if let Some(backups) = backups {
            backups.close_message();
        }

        queue_effect(focus_view);
    });

    use_hook(|| {
        if let Some(window) = web_sys::window() {
            window.set_onhashchange(Some(&listen(move || follow.call(()))));
        }
    });

    fragment
}

// Makes a function for the browser to call when something changes, such as the
// web address. `into_js_value` keeps the function in memory until someone
// closes the page.
fn listen(action: impl FnMut() + 'static) -> Function {
    let listener = Closure::<dyn FnMut()>::new(action);
    listener.into_js_value().unchecked_into()
}

// Puts the style sheet of the chosen look on the page. The screen checker tests
// the page in every look. The checker reads the names of the looks from the
// `data-looks` attribute.
//
// TODO: Save the look with the person's account. If the person signs in on
// another device, that device should show the same look.
fn use_look(looks: &'static [Look]) -> Signal<&'static str> {
    use_hook(|| {
        let names: Vec<_> = looks.iter().map(|look| look.name).collect();
        mark_page("data-looks", &names.join(" "));
    });

    let chosen = use_signal(|| saved_look(looks));

    use_effect(move || {
        let Some(look) = find_look(looks, Some(chosen())) else {
            return;
        };

        if let Some(style) = find("#look") {
            style.set_text_content(Some(look.style_sheet));
        }
    });

    chosen
}

// Puts the theme on the `html` element, so that the style sheets can read it.
// TODO: Save the theme with the person's account. If the person signs in on
// another device, that device should show the same colors.
fn use_theme() -> Signal<Theme> {
    let theme = use_signal(saved_theme);
    let asked = use_media("(prefers-contrast: more)");

    use_effect(move || {
        let theme = theme();
        mark_page("data-theme", theme.name());
        mark_page("data-contrast", theme.contrast(asked()));
    });

    theme
}

fn save(setting: &str, value: &str) {
    let Some(storage) = storage() else {
        return;
    };

    if let Err(problem) = storage.set_item(&saved_as(setting), value) {
        web_sys::console::warn_1(&problem);
    }
}

fn saved_look(looks: &[Look]) -> &'static str {
    let look = find_look(looks, saved(LOOK_SETTING).as_deref());
    look.map_or("", |look| look.name)
}

fn saved_theme() -> Theme {
    let theme = saved(THEME_SETTING).and_then(|name| Theme::from_name(&name));
    theme.unwrap_or_default()
}

fn saved(setting: &str) -> Option<String> {
    storage()?.get_item(&saved_as(setting)).ok()?
}

// Follows a media query, such as `(min-width: 43.75em)`. The signal is true
// while the query matches.
fn use_media(query: &'static str) -> Signal<bool> {
    let matches = move || media_query(query).is_some_and(|query| query.matches());
    let mut is_match = use_signal(matches);
    let follow = use_callback(move |()| is_match.set(matches()));

    use_hook(|| {
        if let Some(query) = media_query(query) {
            query.set_onchange(Some(&listen(move || follow.call(()))));
        }
    });

    is_match
}

fn media_query(query: &str) -> Option<MediaQueryList> {
    web_sys::window()?.match_media(query).ok()?
}

fn storage() -> Option<Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn mark_page(attribute: &str, value: &str) {
    let Some(html) = find("html") else {
        return;
    };

    if let Err(problem) = html.set_attribute(attribute, value) {
        web_sys::console::warn_1(&problem);
    }
}

fn current_fragment() -> String {
    let location = web_sys::window().map(|window| window.location());
    let fragment = location.and_then(|location| location.hash().ok());
    fragment.unwrap_or_default()
}

/// Moves the keyboard focus to the open view. A screen reader then reads the
/// view from the top.
pub(crate) fn focus_view() {
    focus("main");
}

/// Moves the keyboard focus to a part of the page, such as the title of a
/// message. If that part is not on the screen, the page scrolls to it.
pub(crate) fn focus(selector: &str) {
    let Some(element) = find(selector) else {
        return;
    };

    if let Err(problem) = element.focus() {
        web_sys::console::warn_1(&problem);
    }
}

/// Returns true if the keyboard focus is on the element that matches `selector`
/// or on something inside that element.
pub(crate) fn has_focus(selector: &str) -> bool {
    find(selector).is_some_and(|element| {
        let focused = element
            .owner_document()
            .and_then(|page| page.active_element());
        element.contains(focused.as_deref())
    })
}

/// Moves the keyboard focus to a part of the page, such as a button. The
/// browser does not scroll to that part. If a bar covers it,
/// `keep_focus_in_sight` can still scroll the page.
pub(crate) fn focus_without_scrolling(selector: &str) {
    let Some(element) = find(selector) else {
        return;
    };

    let options = FocusOptions::new();
    options.set_prevent_scroll(true);

    if let Err(problem) = element.focus_with_options(&options) {
        web_sys::console::warn_1(&problem);
    }
}

/// Moves the keyboard focus to the element that matches `selector`. The page
/// then scrolls to the top of that element. For example, a screen calls this
/// function when a person opens the next page of a long list.
pub fn show_from_top(selector: &str) {
    focus_without_scrolling(selector);

    if let Some(element) = find(selector) {
        element.scroll_into_view();
    }
}

/// If a part of the page is out of sight, this function scrolls until a person
/// can see that part.
pub(crate) fn scroll_into_sight(selector: &str) {
    let Some(element) = find(selector) else {
        return;
    };

    let options = web_sys::ScrollIntoViewOptions::new();
    options.set_block(web_sys::ScrollLogicalPosition::Nearest);
    element.scroll_into_view_with_scroll_into_view_options(&options);
}

// Each time the keyboard focus moves, scrolls the page to get the control with
// the focus out from under the bars. Without this code,
// [Firefox](https://www.firefox.com/) can leave most of a control there.
fn keep_focus_in_sight() {
    use_hook(|| {
        let Some(window) = web_sys::window() else {
            return;
        };

        // If a popup is open, moving the focus closes it, and the bottom bar
        // gets smaller. This code waits until the browser draws the page again,
        // and then measures the bars.
        let scroll = listen(scroll_to_focus);
        let same_window = window.clone();
        let wait = listen(move || {
            if let Err(problem) = same_window.request_animation_frame(&scroll) {
                web_sys::console::warn_1(&problem);
            }
        });

        // Some parts of the page stop the focus event before it reaches the
        // window. We pass `true` below to give the window the event first.
        let added = window.add_event_listener_with_callback_and_bool("focusin", &wait, true);

        if let Err(problem) = added {
            web_sys::console::warn_1(&problem);
        }
    });
}

fn scroll_to_focus() {
    measure_bars();

    // This code skips the choices in an open list, because the list scrolls to
    // them. If a person clicks a button, the button does not match
    // `:focus-visible`, and the page stays where it is. If the page scrolled
    // during a click, the button could move away from the mouse.
    scroll_into_sight("main :focus-visible:not(.picker-popup *)");
    show_start_of_link();
}

// If a link or a button is too tall for the space between the bars, this
// function shows its start, because its name is there. The function skips text
// fields. A person can click in the middle of a long text, and scrolling would
// move that spot away from the mouse.
fn show_start_of_link() {
    let link = find("main :is(a, button):focus-visible:not(.picker-popup *)");
    let (Some(link), Some(bar)) = (link, find(".top-bar")) else {
        return;
    };

    if link.get_bounding_client_rect().top() < bar.get_bounding_client_rect().bottom() {
        link.scroll_into_view();
    }
}

/// Measures the top bar and the bottom bar. When the browser scrolls to a part
/// of the page, the style sheet uses these heights to keep that part clear of
/// the bars.
pub(crate) fn measure_bars() {
    measure_bar(".top-bar", "--space-above");

    // The More button opens a list inside the bottom bar. If this code measured
    // the bar with the open list, the page would scroll behind the list. When
    // the list closes, the bar gets smaller, and this function runs again.
    measure_bar(".bottom-bar:not(:has(.more-jobs))", "--space-below");
}

// Saves the height of a bar for the style sheet.
fn measure_bar(selector: &str, property: &str) {
    let (Some(bar), Some(html)) = (find(selector), find("html")) else {
        return;
    };

    let height = format!("{}px", bar.offset_height());

    if let Err(problem) = html.style().set_property(property, &height) {
        web_sys::console::warn_1(&problem);
    }
}

/// Writes a problem to the browser's console. A developer can read the problem
/// there.
pub fn warn(problem: &CapturedError) {
    // Without a browser, web-sys panics. The screen tests run without a
    // browser.
    if cfg!(target_family = "wasm") {
        web_sys::console::warn_1(&problem.to_string().into());
    }
}

/// The page keeps working while this task waits for the browser.
pub type BrowserTask<T> = Pin<Box<dyn Future<Output = T>>>;

/// Downloads the file at a web address. If no server answers, the result is the
/// browser's error. If the caller drops the task, the browser stops the
/// download.
pub type Download = fn(&'static str) -> BrowserTask<Result<Answer>>;

/// Holds the first part of the server's answer to a download. The rest of the
/// answer is the file.
pub struct Answer {
    /// This number is the answer's [HTTP status]. If the server sends the file,
    /// the status is 200.
    ///
    /// [HTTP status]: https://developer.mozilla.org/docs/Web/HTTP/Status
    pub status: u16,
    /// This text is the answer's `ETag`. Dispatch-R's server sends a different
    /// `ETag` for each new version of a file.
    pub etag: Option<String>,
    /// The answer came at this time. The number counts the milliseconds since
    /// the start of 1970. See [`date_and_time`](crate::words::date_and_time).
    pub time: f64,
    /// Reads the file. If the connection breaks or the file is not valid UTF-8,
    /// the result is an error.
    pub text: BrowserTask<Result<String>>,
}

// Rust (https://rust-lang.org/) cannot print the task in `text`.
impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answer")
            .field("status", &self.status)
            .field("etag", &self.etag)
            .field("time", &self.time)
            .finish_non_exhaustive()
    }
}

/// Downloads a file with the browser. See [`Download`].
pub fn download(address: &'static str) -> BrowserTask<Result<Answer>> {
    Box::pin(async move {
        let controller = AbortController::new().map_err(|problem| anyhow!("{problem:?}"))?;
        let running = RunningDownload(controller);
        let request = Request::get(address).abort_signal(Some(&running.0.signal()));
        let response = request.send().await?;

        Ok(Answer {
            status: response.status(),
            etag: response.headers().get("etag"),
            time: Date::now(),
            text: Box::pin(async move {
                // The bytes and a Rust `String` are both UTF-8. If we called
                // `response.text()`, the browser would first turn the bytes
                // into a JavaScript string. A long list would then show later.
                let text = String::from_utf8(response.binary().await?)?;
                drop(running);
                Ok(text)
            }),
        })
    })
}

// Stops a download when the page no longer waits for it. Without this type, the
// browser keeps downloading the file. If the page then starts a new download,
// both downloads run together.
struct RunningDownload(AbortController);

impl Drop for RunningDownload {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Writes a date and a time of day in `language`, such as `en-US`. The times
/// are in the time zone of the person's device. See
/// [`date_and_time`](crate::words::date_and_time).
pub(crate) fn date_and_time_in(language: &str, milliseconds: f64) -> (String, String) {
    let date_format = DateTimeFormatOptions::new();
    date_format.set_weekday(WeekdayFormat::Long);
    date_format.set_month(MonthFormat::Long);
    date_format.set_day(DayFormat::Numeric);
    let time_format = DateTimeFormatOptions::new();
    time_format.set_hour(NumericFormat::Numeric);
    time_format.set_minute(NumericFormat::TwoDigit);

    let moment = Date::new(&milliseconds.into());
    let date = moment.to_locale_date_string(language, &date_format);
    let time = moment.to_locale_time_string_with_options(language, &time_format);
    (date.into(), time.into())
}

/// Writes a time from today as a time of day, such as `9:42 AM`. Writes any
/// other time as a day, such as `Thu, Nov 26`. See
/// [`time_or_day`](crate::words::time_or_day).
pub(crate) fn time_or_day_in(language: &str, milliseconds: i64) -> Result<String, TryFromIntError> {
    let milliseconds = Number::try_from(milliseconds)?;
    let moment = Date::new(&milliseconds);

    if moment.to_date_string() == Date::new_0().to_date_string() {
        return Ok(date_and_time_in(language, milliseconds.value_of()).1);
    }

    let format = DateTimeFormatOptions::new();
    format.set_weekday(WeekdayFormat::Short);
    format.set_month(MonthFormat::Short);
    format.set_day(DayFormat::Numeric);
    Ok(moment.to_locale_date_string(language, &format).into())
}

fn find(selector: &str) -> Option<HtmlElement> {
    // Without a browser, web-sys panics. The screen tests run without a
    // browser.
    if cfg!(not(target_family = "wasm")) {
        return None;
    }

    let document = web_sys::window()?.document()?;
    let element = document.query_selector(selector).ok()??;
    element.dyn_into().ok()
}

fn browser_languages() -> Vec<String> {
    let Some(window) = web_sys::window() else {
        return Vec::new();
    };

    let tags = window.navigator().languages();
    tags.iter().filter_map(|tag| tag.as_string()).collect()
}

// Dispatch-R sets the page's language after it finds out which languages the
// person reads.
fn set_page_language(words: &Words) {
    if let Some(language) = words.language() {
        mark_page("lang", &language.to_string());
    }
}
