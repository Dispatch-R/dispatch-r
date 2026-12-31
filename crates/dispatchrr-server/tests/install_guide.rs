//! Reads the examples in `docs/install.md` with the functions that read the
//! server's settings files. A person copies these examples, so the server has
//! to accept each one.
//!
//! [pulldown-cmark](https://crates.io/crates/pulldown-cmark) can read Markdown.
//! We do not need it here. The guide has each example in a TOML block or
//! between single backticks. The test fails if it finds two backticks in a row.

use std::collections::BTreeMap;
use std::fs;

use dispatchrr_equipment_server::read_settings;
use dispatchrr_server_shell::install_settings::read_install_settings;
use toml::{Spanned, Table, Value};

const FILES: [&str; 2] = ["install.toml", "layout.toml"];

// Returns the guide's TOML blocks, and each file name and each setting between
// single backticks. Leaves out the other code blocks, because they have
// commands and not settings.
fn code_in(guide: &str) -> impl Iterator<Item = &str> {
    let parts = guide.split("```").enumerate();
    parts.flat_map(|(index, part)| {
        let is_block = index % 2 == 1;
        let block = part.strip_prefix("toml").filter(|_| is_block);
        let words = part.split('`').skip(1).step_by(2);
        let words = words.filter(|word| FILES.contains(word) || word.contains(" = "));
        block.into_iter().chain(words.filter(move |_| !is_block))
    })
}

// Returns the change with the settings of `example` that it does not name. The
// tables of `example` are left out, because every table is optional.
fn with_missing_settings(change: &str, example: &str) -> String {
    let changed = change.parse::<Table>().unwrap_or_default();
    let settings = toml::from_str::<BTreeMap<String, Spanned<Value>>>(example).unwrap_or_default();
    let mut text = String::new();

    for (name, value) in settings {
        let source = &example[value.span()];
        let is_line = !value.get_ref().is_table() || source.starts_with('{');

        if is_line && !changed.contains_key(&name) {
            text.extend([&name, " = ", source, "\n"]);
        }
    }

    text + change
}

// In an example, the comment `# or "layout"` means that a person can also write
// `"layout"` on that line. For each value in such a comment, returns the
// example with that value.
fn with_other_values(example: &str) -> Vec<String> {
    let mut examples = vec![];

    for line in example.lines() {
        let Some((name, value)) = line.split_once(" = ") else {
            continue;
        };

        let comment = value.split_once(" # ").map_or("", |(_, comment)| comment);
        let texts = comment.split('"').skip(1).step_by(2);
        let texts = texts.map(|text| format!("\"{text}\""));
        let tables = comment.split('{').skip(1);
        let tables = tables.filter_map(|rest| Some(format!("{{{}}}", rest.split_once('}')?.0)));

        for value in texts.chain(tables) {
            examples.push(example.replacen(line, &format!("{name} = {value}"), 1));
        }
    }

    examples
}

// Returns the name of the settings file and the text of each example. The first
// example of a file is complete. Each later example shows only the lines to
// change, so this function adds the settings that the example leaves out.
fn examples_in(guide: &str) -> Vec<(&str, String)> {
    let mut file = "";
    let mut complete = BTreeMap::new();
    let mut examples = vec![];

    for code in code_in(guide) {
        if FILES.contains(&code) {
            file = code;
            continue;
        }

        let first = *complete.entry(file).or_insert(code);
        let text = with_missing_settings(code, first);

        for text in with_other_values(&text).into_iter().chain([text]) {
            examples.push((file, text));
        }
    }

    examples
}

fn mistake_in(file: &str, text: &str) -> Option<String> {
    let mistake = match file {
        "install.toml" => read_install_settings(text).err()?.to_string(),
        "layout.toml" => read_settings(text).err()?.to_string(),
        _ => "the guide does not name the file of this example".to_owned(),
    };

    Some(format!("{file}: {mistake}\n{text}"))
}

const MADE_UP_GUIDE: &str = r#"
Write `layout.toml`:
```toml
a = 1 # or "x", or { y = 2 }
b = 3

[t] # a table
c = 4
```
Run this:
```sh
d = 5
```
Then write `a = 6`, or add a table:

   ```toml
   [u]
   c = 8 # or "z"
   ```
"#;

#[test]
fn each_value_in_a_guide_becomes_an_example() {
    let expected = [
        "\na = \"x\"\nb = 3\n\n[t] # a table\nc = 4\n",
        "\na = { y = 2 }\nb = 3\n\n[t] # a table\nc = 4\n",
        "\na = 1 # or \"x\", or { y = 2 }\nb = 3\n\n[t] # a table\nc = 4\n",
        "b = 3\na = 6",
        "a = 1\nb = 3\n\n   [u]\n   c = \"z\"\n   ",
        "a = 1\nb = 3\n\n   [u]\n   c = 8 # or \"z\"\n   ",
    ];
    let expected = expected.map(|text| ("layout.toml", text.to_owned()));
    assert_eq!(examples_in(MADE_UP_GUIDE), expected);
}

#[test]
fn a_mistake_in_an_example_is_reported() {
    for file in FILES {
        let mistake = mistake_in(file, "speed = 1").unwrap();
        assert!(mistake.contains("unknown field `speed`"), "{mistake}");
    }
}

#[test]
fn the_server_accepts_every_settings_example_in_the_install_guide() {
    let guide = fs::read_to_string("../../docs/install.md").unwrap();
    let without_blocks = guide.replace("```", "");
    assert!(!without_blocks.contains("``"), "use single backticks");

    let examples = examples_in(&guide);

    for name in FILES {
        assert!(examples.iter().any(|(file, _)| *file == name), "{name}");
    }

    let mistakes = examples
        .iter()
        .filter_map(|(file, text)| mistake_in(file, text));
    assert_eq!(mistakes.collect::<Vec<_>>(), Vec::<String>::new());
}
