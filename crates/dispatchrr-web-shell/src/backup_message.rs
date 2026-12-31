//! Shows a message if Dispatch-R cannot copy the layout's changes into the
//! layout's folder. The screen calls such a copy a backup.
//!
//! After the second failed try, the page shows a short line of text. A press on
//! the line opens a message below the heading of the page. The message has the
//! reason. When a backup works again, the line and the message go away.
//!
//! TODO: The page has no sign-in yet. Once people can sign in, show the line
//! only to people who may change the layout.
//!
//! TODO: On a page with train controls, show the line only if the top bar has
//! room for it. If the bar has no room, the line pushes the controls down, and
//! a person can press the wrong one.
//!
//! TODO: Give the message a button that starts a backup at once. A person who
//! has just made room on a disk should not have to wait for the next try.

use dioxus::core::{anyhow, queue_effect};
use dioxus::prelude::*;
use dispatchrr_core::backup::{BackupFailure, BackupProblem, BackupState};
use dispatchrr_core::{FluentArgs, MessageError};
use futures_timer::Delay;

use crate::browser::{Download, focus, focus_without_scrolling, has_focus, warn};
use crate::icons::{WARNING_ICON, draw_icon};
use crate::requests::{RequestTimes, within};
use crate::words::{TimeOrDay, message, message_with};

const STATE_ADDRESS: &str = "/api/v0/layout/backup";

// The HTTP status of an answer that has the state.
const OK: u16 = 200;

// A network drive that is only waking up can make one try fail. The next try
// follows one minute later, or five minutes later if the layout is closed.
const FAILED_TRIES_BEFORE_A_MESSAGE: u32 = 2;

const TITLE: &str = "backup-title";
const TEXT: &str = "backup-text";
// The tests find the controls by these names. The code that moves the keyboard
// focus uses the names too.
const LINE_CONTROL: &str = "backup";
const CLOSE_CONTROL: &str = "close-backup-message";
const LINE: &str = "[data-control=backup]";
const MESSAGE: &str = ".backup-message";

/// Holds the last answer about the backups. If the page's root component shares
/// these values as a [Dioxus](https://dioxuslabs.com/) context, the page shows
/// a message about failed backups.
#[derive(Debug, Clone, Copy)]
pub struct Backups {
    download: Download,
    time_or_day: TimeOrDay,
    times: RequestTimes,
    // The value is `None` until there is something to tell a person.
    failure: Signal<Option<BackupFailure>>,
    is_open: Signal<bool>,
    has_wide_bar: Signal<bool>,
    // A screen reader reads this text aloud when the text changes.
    spoken: Signal<String>,
}

impl Backups {
    /// Starts with no message. The page then asks the server through
    /// `download`.
    pub fn new(download: Download, time_or_day: TimeOrDay, times: RequestTimes) -> Self {
        Self {
            download,
            time_or_day,
            times,
            failure: Signal::new(None),
            is_open: Signal::new(false),
            has_wide_bar: Signal::new(false),
            spoken: Signal::new(String::new()),
        }
    }

    /// Sets whether the top bar has room for the line. If it has no room, the
    /// line is below the bar and scrolls away with the page.
    pub fn set_has_wide_bar(mut self, has_wide_bar: bool) {
        self.has_wide_bar.set(has_wide_bar);
    }

    /// Closes the message when a person goes to another page. The line in the
    /// top bar stays.
    pub(crate) fn close_message(mut self) {
        self.is_open.set(false);
    }

    // Asks the server about the backups once. If no answer arrives, the screen
    // stays as it is.
    async fn ask(self) {
        let answer = within(self.times.longest_answer, self.read_state()).await;

        if let Err(problem) = answer.and_then(|state| self.show(state)) {
            warn(&problem);
        }
    }

    async fn read_state(self) -> Result<BackupState> {
        let answer = (self.download)(STATE_ADDRESS).await?;

        if answer.status != OK {
            return Err(anyhow!("the server answered with status {}", answer.status).into());
        }

        Ok(serde_json::from_str(&answer.text.await?)?)
    }

    fn show(mut self, state: BackupState) -> Result<()> {
        // Right after a start, the server has not tried a backup yet. A line
        // that is already there stays.
        if !state.was_tried {
            self.say(String::new());
            return Ok(());
        }

        let has_line = self.failure.peek().is_some();

        // Once the line is there, it stays until a backup works. If the server
        // starts again, it counts the failed tries from the start.
        let failure = state
            .failure
            .filter(|failure| has_line || failure.failed_tries >= FAILED_TRIES_BEFORE_A_MESSAGE);

        let spoken = match &failure {
            Some(failure) if !has_line => Some(self.line_text(failure)?),
            None if has_line => {
                self.hide();
                Some(message("web-shell-backup-works")?)
            }
            _ => None,
        };

        // A screen reader reads a text aloud once. The page then removes the
        // text, because it can become false.
        self.say(spoken.unwrap_or_default());

        // The page draws the line again after each answer. If the day has ended
        // since the last answer, the line now shows the date of the last
        // backup.
        self.failure.set(failure);
        Ok(())
    }

    fn hide(mut self) {
        // If the keyboard focus is on the line or in the message, it would be
        // lost when they go away. The focus moves to the page's contents.
        if has_focus(LINE) || has_focus(MESSAGE) {
            focus_without_scrolling("main");
        }

        self.is_open.set(false);
    }

    fn say(mut self, text: String) {
        if *self.spoken.peek() != text {
            self.spoken.set(text);
        }
    }

    fn line_text(self, failure: &BackupFailure) -> Result<String> {
        Ok(match self.time_of_backup(failure)? {
            Some(time) => message_with("web-shell-backup-since", &time)?,
            None => message("web-shell-backup-none")?,
        })
    }

    fn title(self, failure: &BackupFailure) -> Result<String> {
        Ok(match self.time_of_backup(failure)? {
            Some(time) => message_with("web-shell-backup-title", &time)?,
            None => message("web-shell-backup-title-none")?,
        })
    }

    // Returns the value of `$time` in the texts. If the layout has no backup
    // yet, the result is `None`.
    fn time_of_backup(self, failure: &BackupFailure) -> Result<Option<FluentArgs<'static>>> {
        let Some(time) = failure.last_backup else {
            return Ok(None);
        };

        let mut args = FluentArgs::new();
        args.set("time", (self.time_or_day)(time)?);
        Ok(Some(args))
    }

    fn press_line(mut self) {
        let opens = !*self.is_open.peek();
        self.is_open.set(opens);

        if opens {
            queue_effect(|| focus(&format!("#{TITLE}")));
        }
    }

    fn press_close(self) {
        self.close_message();
        queue_effect(|| focus_without_scrolling(LINE));
    }
}

// TODO: Show that Dispatch-R repairs damaged data. Dispatch-R first needs a way
// to repair the database while it runs.
fn reason_text(reason: BackupProblem) -> Result<String, MessageError> {
    match reason {
        BackupProblem::FolderDiskFull => message("web-shell-backup-folder-full"),
        BackupProblem::FolderNotFound => message("web-shell-backup-no-folder"),
        BackupProblem::NoPermission => message("web-shell-backup-no-permission"),
        BackupProblem::OwnDiskFull => message("web-shell-backup-computer-full"),
        BackupProblem::DamagedData | BackupProblem::Other => message("web-shell-backup-failed"),
    }
}

/// Draws the line about failed backups. The frame has one of these components
/// in the top bar and one below it. Only one of them shows the line. If the
/// page shares no [`Backups`], this component draws nothing.
#[component]
pub(crate) fn BackupLine(in_top_bar: bool) -> Element {
    let Some(backups) = try_use_context::<Backups>() else {
        return rsx! {};
    };

    let failure = backups.failure.read();
    let failure = failure.as_ref();

    let Some(failure) = failure.filter(|_| (backups.has_wide_bar)() == in_top_bar) else {
        return rsx! {};
    };

    let line = backups.line_text(failure)?;
    let see_why = message("web-shell-backup-see-why")?;

    rsx! {
        div { class: "backup-line", "data-component": "backup-line",
            button {
                r#type: "button",
                "data-control": LINE_CONTROL,
                aria_expanded: (backups.is_open)(),
                onclick: move |_| backups.press_line(),
                {line}
                // People see the dot. Only screen readers read the period.
                span { aria_hidden: "true", " · " }
                span { class: "hidden-text", ". " }
                span { class: "backup-why", {see_why} }
            }
        }
    }
}

/// Asks the server about the backups while the page is open. Screen readers
/// announce the news. If the page shares no [`Backups`], this component does
/// nothing.
#[component]
pub(crate) fn BackupSpeech() -> Element {
    let backups = try_use_context::<Backups>();
    use_future(move || async move {
        let Some(backups) = backups else {
            return;
        };

        loop {
            backups.ask().await;
            Delay::new(backups.times.pause).await;
        }
    });
    let text = backups.map(|backups| (backups.spoken)());

    rsx! {
        if let Some(text) = text {
            p { role: "status", class: "hidden-text", "data-announce": "", {text} }
        }
    }
}

/// Draws the message about failed backups. Put this component below the heading
/// of each page. If no message is open, or if the page shares no [`Backups`],
/// the component draws nothing.
#[component]
pub fn BackupMessage() -> Element {
    let Some(backups) = try_use_context::<Backups>() else {
        return rsx! {};
    };
    let failure = (backups.failure)().filter(|_| (backups.is_open)());
    let Some(failure) = failure else {
        return rsx! {};
    };

    let title = backups.title(&failure)?;
    let reason = reason_text(failure.reason)?;

    // If a change may be lost, the message does not promise that the changes
    // are saved.
    let saved = match (failure.are_changes_saved, failure.last_backup) {
        (false, _) => None,
        (true, Some(_)) => Some(message("web-shell-backup-saved")?),
        (true, None) => Some(message("web-shell-backup-saved-none")?),
    };

    let close = message("web-shell-backup-close")?;

    rsx! {
        section { class: "backup-message", "data-component": "message", aria_labelledby: TITLE,
            {draw_icon(WARNING_ICON)}
            div {
                h2 { id: TITLE, tabindex: "-1", aria_describedby: TEXT, {title} }
                p { id: TEXT,
                    if let Some(saved) = saved {
                        {saved}
                        " "
                    }
                    {reason}
                }
            }
            div { class: "message-buttons",
                button {
                    r#type: "button",
                    class: "page-button",
                    "data-control": CLOSE_CONTROL,
                    onclick: move |_| backups.press_close(),
                    {close}
                }
            }
        }
    }
}
