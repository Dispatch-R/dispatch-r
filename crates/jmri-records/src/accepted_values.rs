//! Finds values that [JMRI](https://www.jmri.org/) refuses in its windows, and
//! values that an XML file cannot hold. See "Road numbers that JMRI's windows
//! refuse" in `docs/reference/jmri-inventory-files.md` for the rules.

use crate::cars_edit::ounces;

/// The most characters that a road number can have before its first hyphen.
const LONGEST_NUMBER: usize = 10;

/// Finds out whether JMRI's windows accept a road number, such as `12345-0042`.
/// JMRI 5.2 also refuses every road number that is longer than 10 characters.
/// This function follows JMRI 5.16, which accepts some longer numbers.
pub fn accepts_road_number(number: &str) -> bool {
    if number.contains(['.', '<', '>', ':', '"', '/', '\\', '|', '?', '*']) {
        return false;
    }

    if number.chars().count() <= LONGEST_NUMBER {
        return true;
    }

    let Some((start, rest)) = number.split_once('-') else {
        return false;
    };

    let ending = rest.split('-').next().unwrap_or_default();
    start.chars().count() <= LONGEST_NUMBER && (is_whole_number(ending) || in_parentheses(ending))
}

/// Finds out whether a text is a car's weight in ounces, such as `2.5`. JMRI
/// multiplies this number to work out the weight in tons. An empty text means
/// that no weight is recorded.
pub fn accepts_weight(text: &str) -> bool {
    ounces(text).is_some()
}

/// Finds out whether an XML file can hold every character of a text. See
/// <https://www.w3.org/TR/xml/#charsets> for the list of characters.
pub fn accepts_text(text: &str) -> bool {
    text.chars().all(|letter| match letter {
        '\t' | '\n' | '\r' => true,
        '\u{FFFE}' | '\u{FFFF}' => false,
        _ => letter >= ' ',
    })
}

// JMRI accepts whole numbers up to 2147483647, which is the largest `i32`.
fn is_whole_number(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit()) && text.parse::<i32>().is_ok()
}

fn in_parentheses(text: &str) -> bool {
    let inside = text
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'));
    inside.is_some_and(|inside| !inside.is_empty())
}
