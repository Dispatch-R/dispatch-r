//! The home program is the railroad program that a layout's data is kept for.
//! It may have no field for the name of a car or locomotive. This module writes
//! the name and the description into the comment, as in `"C.K. Holliday" needs
//! work on tender`. It can also read them back. See section 1 of
//! `docs/architecture/0005-inventory.md` for the rules.
//!
//! Some layouts keep a label code at the start of the comment. Take the code
//! off before you call a function in this module. Put the code back in front of
//! the new comment.

/// The name and the description of a car or locomotive. Either one can be
/// empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameAndDescription {
    /// The name without the quotes around it, such as `C.K. Holliday`.
    pub name: String,
    /// The description, such as `needs work on tender`.
    pub description: String,
}

impl NameAndDescription {
    /// Splits a comment into a name and a description.
    pub fn read(comment: &str) -> NameAndDescription {
        let text = comment.trim_start();
        let (name, description) = split_name(text).unwrap_or(("", text));

        NameAndDescription {
            name: name.to_owned(),
            description: description.to_owned(),
        }
    }

    /// Returns the new comment. If neither text differs from `old_comment`, the
    /// comment stays the same. If a straight double quote is inside the name or
    /// starts a new description, the quote becomes a curly quote.
    pub fn write(&self, old_comment: &str) -> String {
        let old = NameAndDescription::read(old_comment);

        if *self == old {
            return old_comment.to_owned();
        }

        let name = with_curly_quotes(self.name.trim());
        let description = self.description.trim();

        // After a name, a straight quote in the old description does no harm.
        let is_old = !name.is_empty() && self.description == old.description;

        let description = match description.strip_prefix('"') {
            Some(rest) if !is_old => format!("“{rest}"),
            _ => description.to_owned(),
        };

        if name.is_empty() {
            return description;
        }

        format!("\"{name}\" {description}").trim_end().to_owned()
    }
}

fn split_name(text: &str) -> Option<(&str, &str)> {
    let (name, description) = text.strip_prefix('"')?.split_once('"')?;
    let name = name.trim();
    (!name.is_empty()).then_some((name, description.trim_start()))
}

fn with_curly_quotes(name: &str) -> String {
    let mut is_word_start = true;

    name.chars()
        .map(|letter| {
            let curly = if is_word_start { '“' } else { '”' };
            is_word_start = letter.is_whitespace() || letter == '(';
            if letter == '"' { curly } else { letter }
        })
        .collect()
}
