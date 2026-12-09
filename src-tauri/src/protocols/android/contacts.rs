//! Phone contacts for the Selective backup: read with `content query`, parsed into a small JSON
//! payload that is then encrypted like every other archive.
//!
//! Verified on a POCO F6 (Android 16, HyperOS) in December 2026, as the adb shell user, no root:
//! * `content query` prints one `Row: <n> col=value, col=value, ...` line per result on stdout and
//!   `No result found.` when there is none. Errors go to stderr only, and the exit status is 0 in
//!   every case: an empty stdout therefore means "failed", never "no contacts".
//! * Without a projection a row has ~80 columns, values with commas and a BLOB column printed after
//!   a line break, which cannot be parsed reliably. With a projection a row has only those columns,
//!   in the requested order.
//! * The same number is listed several times: every account that knows the contact (Google, SIM,
//!   messaging apps) keeps its own copy, all under the contact's one display name.
//! * Without `_id` in the projection the phone drops rows that are identical in every requested
//!   column (325 rows with `_id`, 200 without, on that phone). Nothing is lost: both gave the same
//!   entries after the de-duplication below, which merges more than that anyway.
//!
//! The parser is a pure function so it can be tested without a phone.

use crate::core::pal::PalError;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

/// `adb -s <serial>` arguments that list every phone number with its contact's name, its type and
/// the number as normalized by Android. Constant on purpose: everything after `shell` is parsed
/// again by the phone's shell, so no user-controlled text may ever be added here.
pub const QUERY_PHONES_ARGS: [&str; 7] = [
    "shell",
    "content",
    "query",
    "--uri",
    "content://com.android.contacts/data/phones",
    "--projection",
    // Name, number as stored, phone type (Phone.TYPE_*), label of a custom type, E.164 form.
    "display_name:data1:data2:data3:data4",
];

/// Identifies the decrypted payload of a contacts backup.
pub const PAYLOAD_FORMAT: &str = "kod.contacts";
/// Raised on an incompatible change of [`ContactsPayload`].
pub const PAYLOAD_VERSION: u32 = 1;

const NO_RESULT: &str = "No result found.";
const ROW_PREFIX: &str = "Row: ";
/// How `content query` prints a NULL value.
const NULL: &str = "NULL";

/// One phone number of a contact. Wiped from memory when dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct PhoneEntry {
    /// The contact's display name; empty when it has none.
    pub name: String,
    /// The number as the phone stores it, e.g. "+30 21 0000 0000".
    pub number: String,
    /// Android's phone type (`ContactsContract.CommonDataKinds.Phone.TYPE_*`: 0 custom, 1 home,
    /// 2 mobile, 3 work, ...); `None` when the phone reports none.
    #[serde(rename = "type")]
    pub phone_type: Option<i32>,
    /// The user's own name for the type when it is 0 (custom), e.g. "Holiday home".
    pub label: Option<String>,
}

/// Decrypted payload of a contacts backup (JSON, encrypted before it is written).
#[derive(Debug, Serialize, Deserialize)]
pub struct ContactsPayload {
    /// Always [`PAYLOAD_FORMAT`].
    pub format: String,
    /// Always [`PAYLOAD_VERSION`] for archives written by this version.
    pub version: u32,
    pub phones: Vec<PhoneEntry>,
}

/// One row of the query output, borrowed from it (no copy of the personal data yet).
struct Row<'a> {
    name: &'a str,
    number: &'a str,
    phone_type: Option<i32>,
    label: Option<&'a str>,
    /// E.164 form computed by Android; `None` when it could not normalize the number.
    normalized: Option<&'a str>,
}

impl Row<'_> {
    /// What makes two rows the same number: Android's E.164 form when known, otherwise the digits
    /// (and a leading `+`) of the stored number, so "+30 21 0000 0000" and "+302100000000" match.
    fn number_key(&self) -> impl Iterator<Item = char> + '_ {
        let source = self.normalized.unwrap_or(self.number);
        source
            .char_indices()
            .filter(|&(i, c)| c.is_ascii_digit() || (i == 0 && c == '+'))
            .map(|(_, c)| c)
    }

    fn same_number(&self, other: &Row<'_>) -> bool {
        self.number_key().eq(other.number_key())
    }

    /// Sort order: by name, then by number, so duplicates end up next to each other. Within one
    /// number the row with a phone type (then with a label) comes first, so de-duplication keeps
    /// the most complete copy.
    fn order(&self, other: &Row<'_>) -> Ordering {
        self.name
            .cmp(other.name)
            .then_with(|| self.number_key().cmp(other.number_key()))
            .then_with(|| {
                (self.phone_type.is_none(), self.phone_type)
                    .cmp(&(other.phone_type.is_none(), other.phone_type))
            })
            .then_with(|| {
                (self.label.is_none(), self.label).cmp(&(other.label.is_none(), other.label))
            })
            .then_with(|| self.number.cmp(other.number))
    }
}

/// `None` for the printed NULL marker and for empty text.
fn non_null(value: &str) -> Option<&str> {
    match value.trim() {
        "" | NULL => None,
        v => Some(v),
    }
}

/// Splits the output into rows. A row normally fills one line; should a value contain a line
/// break, the following line(s) belong to the same row (they do not start with `Row: `).
fn split_rows(text: &str) -> Option<Vec<&str>> {
    let mut starts = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with(ROW_PREFIX) {
            starts.push(offset);
        }
        offset += line.len();
    }
    // Anything before the first row is not query output.
    if starts.first() != Some(&0) {
        return None;
    }
    starts.push(text.len());
    Some(
        starts
            .windows(2)
            .map(|w| text[w[0]..w[1]].trim_end_matches(['\r', '\n']))
            .collect(),
    )
}

/// Parses `Row: <n> display_name=<name>, data1=<number>, data2=<type>, data3=<label>,
/// data4=<e164>`. The values are split from the right: a name or a label may contain commas, but
/// the values after them never contain `, dataN=`. `None` when the row does not have this shape.
fn parse_row(row: &str) -> Option<Row<'_>> {
    let rest = row.strip_prefix(ROW_PREFIX)?;
    let (index, rest) = rest.split_once(' ')?;
    if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let rest = rest.strip_prefix("display_name=")?;
    let (rest, normalized) = rest.rsplit_once(", data4=")?;
    let (rest, label) = rest.rsplit_once(", data3=")?;
    let (rest, phone_type) = rest.rsplit_once(", data2=")?;
    let (name, number) = rest.rsplit_once(", data1=")?;
    Some(Row {
        // A contact without a name is printed as NULL.
        name: if name == NULL { "" } else { name },
        number: number.trim(),
        phone_type: non_null(phone_type).and_then(|t| t.parse().ok()),
        label: non_null(label),
        normalized: non_null(normalized),
    })
}

/// Parses the stdout of [`QUERY_PHONES_ARGS`] into phone entries, without duplicates and sorted by
/// name and number. Rows without a number are skipped. Fails when the phone returned nothing (the
/// query failed) or when any row has an unexpected shape, so a backup is never silently partial.
/// Error messages never contain contact data.
pub fn parse_phones(stdout: &str) -> Result<Vec<PhoneEntry>, PalError> {
    let text = stdout.trim();
    if text == NO_RESULT {
        return Ok(Vec::new());
    }
    if text.is_empty() {
        return Err(PalError::Transport(
            "The phone did not return its contacts list".to_string(),
        ));
    }
    let rows = split_rows(text).ok_or_else(|| {
        PalError::Transport("The phone returned an unexpected contacts list".to_string())
    })?;

    let total = rows.len();
    let mut parsed = Vec::with_capacity(total);
    let mut malformed = 0usize;
    for row in rows {
        match parse_row(row) {
            Some(r) if non_null(r.number).is_some() => parsed.push(r),
            Some(_) => {} // no number: nothing to back up
            None => malformed += 1,
        }
    }
    if malformed > 0 {
        return Err(PalError::Transport(format!(
            "{malformed} of {total} contact rows could not be read; no backup was created"
        )));
    }

    parsed.sort_by(|a, b| a.order(b));
    // Keeps the first row of every (name, number) run: the most complete copy.
    parsed.dedup_by(|later, kept| later.name == kept.name && later.same_number(kept));

    Ok(parsed
        .into_iter()
        .map(|r| PhoneEntry {
            name: r.name.to_string(),
            number: r.number.to_string(),
            phone_type: r.phone_type,
            label: r.label.map(str::to_string),
        })
        .collect())
}

/// Serializes the entries as the [`ContactsPayload`] JSON that gets encrypted. The buffer is wiped
/// when dropped; it is sized up front so it is (normally) never reallocated, which would leave an
/// unwiped copy behind.
pub fn encode_payload(phones: Vec<PhoneEntry>) -> Result<Zeroizing<Vec<u8>>, PalError> {
    let estimate = 64
        + phones
            .iter()
            .map(|p| {
                let label = p.label.as_ref().map_or(0, String::len);
                2 * (p.name.len() + p.number.len() + label) + 64
            })
            .sum::<usize>();
    let payload = ContactsPayload {
        format: PAYLOAD_FORMAT.to_string(),
        version: PAYLOAD_VERSION,
        phones,
    };
    let mut buf = Zeroizing::new(Vec::with_capacity(estimate));
    serde_json::to_writer(&mut *buf, &payload)
        .map_err(|e| PalError::Transport(format!("Contacts serialization failed: {e}")))?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every name and number below is made up. The shape follows real output of
    // `content query ... --projection display_name:data1:data2:data3:data4` (Android 16).

    fn entry(name: &str, number: &str, phone_type: Option<i32>) -> PhoneEntry {
        PhoneEntry {
            name: name.to_string(),
            number: number.to_string(),
            phone_type,
            label: None,
        }
    }

    #[test]
    fn parses_rows_and_sorts_them() {
        let out = "Row: 0 display_name=Zoe Test, data1=+30 690 000 0001, data2=2, data3=NULL, data4=+306900000001\n\
                   Row: 1 display_name=Άννα Δοκιμή, data1=210 000 0002, data2=1, data3=NULL, data4=+302100000002\n\
                   Row: 2 display_name=Bob Test, data1=+30 690 000 0003, data2=3, data3=NULL, data4=+306900000003\n";
        let phones = parse_phones(out).expect("valid output");
        assert_eq!(
            phones,
            vec![
                entry("Bob Test", "+30 690 000 0003", Some(3)),
                entry("Zoe Test", "+30 690 000 0001", Some(2)),
                // Greek sorts after Latin (byte order); the text itself is kept as is.
                entry("Άννα Δοκιμή", "210 000 0002", Some(1)),
            ]
        );
    }

    #[test]
    fn custom_type_keeps_its_label() {
        let out =
            "Row: 0 display_name=Test, data1=0000000001, data2=0, data3=Boat, Deck 2, data4=NULL";
        let mut expected = entry("Test", "0000000001", Some(0));
        expected.label = Some("Boat, Deck 2".to_string());
        assert_eq!(parse_phones(out).expect("valid"), vec![expected]);
    }

    #[test]
    fn no_result_is_an_empty_list() {
        assert_eq!(parse_phones("No result found.\n").expect("empty"), vec![]);
    }

    #[test]
    fn empty_output_is_an_error_not_an_empty_list() {
        // What stdout holds when the query failed: the error went to stderr, exit status 0.
        assert!(parse_phones("").is_err());
        assert!(parse_phones("  \r\n").is_err());
    }

    #[test]
    fn unexpected_output_is_an_error() {
        assert!(parse_phones("Error while accessing provider:com.android.contacts").is_err());
        // A row without the requested columns (e.g. the query ran without the projection).
        assert!(parse_phones("Row: 0 _id=1, display_name=Test, data1=1").is_err());
        // One bad row fails the whole list: a partial backup must not look complete.
        let one_bad = "Row: 0 display_name=Test, data1=1, data2=2, data3=NULL, data4=NULL\n\
                       Row: x broken\n";
        assert!(parse_phones(one_bad).is_err());
    }

    #[test]
    fn error_messages_do_not_contain_contact_data() {
        let err = parse_phones("Row: 0 display_name=Secret Name, data1=+300000000000")
            .expect_err("malformed");
        let text = err.to_string();
        assert!(!text.contains("Secret"));
        assert!(!text.contains("300000000000"));
    }

    #[test]
    fn name_with_commas_and_key_like_text_is_kept_whole() {
        let out = "Row: 0 display_name=Test, Jr., data1=x, data1=0000000001, data2=2, data3=NULL, data4=NULL";
        assert_eq!(
            parse_phones(out).expect("valid"),
            vec![entry("Test, Jr., data1=x", "0000000001", Some(2))]
        );
    }

    #[test]
    fn value_with_a_line_break_stays_in_its_row() {
        let out =
            "Row: 0 display_name=Two\nLines, data1=0000000001, data2=2, data3=NULL, data4=NULL\n\
                   Row: 1 display_name=One, data1=0000000002, data2=2, data3=NULL, data4=NULL";
        let phones = parse_phones(out).expect("valid");
        assert_eq!(phones.len(), 2);
        assert_eq!(phones[1], entry("Two\nLines", "0000000001", Some(2)));
    }

    #[test]
    fn crlf_line_ends_are_accepted() {
        let out = "Row: 0 display_name=A, data1=0000000001, data2=2, data3=NULL, data4=NULL\r\n\
                   Row: 1 display_name=B, data1=0000000002, data2=1, data3=NULL, data4=NULL\r\n";
        assert_eq!(
            parse_phones(out).expect("valid"),
            vec![
                entry("A", "0000000001", Some(2)),
                entry("B", "0000000002", Some(1))
            ]
        );
    }

    #[test]
    fn null_values() {
        let out = "Row: 0 display_name=NULL, data1=0000000001, data2=NULL, data3=NULL, data4=NULL\n\
                   Row: 1 display_name=No Number, data1=NULL, data2=2, data3=NULL, data4=NULL\n\
                   Row: 2 display_name=Odd Type, data1=0000000002, data2=abc, data3=NULL, data4=NULL";
        assert_eq!(
            parse_phones(out).expect("valid"),
            vec![
                // No name: kept with an empty name. No number: skipped. Unreadable type: None.
                entry("", "0000000001", None),
                entry("Odd Type", "0000000002", None),
            ]
        );
    }

    #[test]
    fn copies_of_the_same_number_are_merged() {
        // The same contact seen through Google, the SIM and a messaging app, in different formats.
        let out = "Row: 0 display_name=Test, data1=+30 690 000 0001, data2=NULL, data3=NULL, data4=+306900000001\n\
                   Row: 1 display_name=Test, data1=6900000001, data2=2, data3=NULL, data4=+306900000001\n\
                   Row: 2 display_name=Test, data1=+306900000001, data2=7, data3=NULL, data4=+306900000001\n\
                   Row: 3 display_name=Test, data1=+30 690 000 0009, data2=2, data3=NULL, data4=+306900000009\n";
        assert_eq!(
            parse_phones(out).expect("valid"),
            vec![
                // One entry per number; the copy with the lowest known type wins.
                entry("Test", "6900000001", Some(2)),
                entry("Test", "+30 690 000 0009", Some(2)),
            ]
        );
    }

    #[test]
    fn without_e164_the_digits_decide() {
        let out = "Row: 0 display_name=Test, data1=000 0001, data2=2, data3=NULL, data4=NULL\n\
                   Row: 1 display_name=Test, data1=0000001, data2=2, data3=NULL, data4=NULL\n\
                   Row: 2 display_name=Other, data1=0000001, data2=2, data3=NULL, data4=NULL\n";
        assert_eq!(
            parse_phones(out).expect("valid"),
            vec![
                // Same number under another name is a different entry.
                entry("Other", "0000001", Some(2)),
                entry("Test", "000 0001", Some(2)),
            ]
        );
    }

    #[test]
    fn payload_is_versioned_json_that_reads_back() {
        let mut custom = entry("", "0000000002", Some(0));
        custom.label = Some("Σκάφος".to_string());
        let phones = vec![
            entry("Άννα \"Δ\"", "+30 690 000 0001", Some(2)),
            custom,
            entry("No Type", "0000000003", None),
        ];
        let json = encode_payload(phones.clone()).expect("serializes");
        let back: ContactsPayload = serde_json::from_slice(&json).expect("reads back");
        assert_eq!(back.format, PAYLOAD_FORMAT);
        assert_eq!(back.version, PAYLOAD_VERSION);
        assert_eq!(back.phones, phones);
        // The phone type is stored under the plain name "type".
        let text = std::str::from_utf8(&json).expect("utf-8");
        assert!(text.contains("\"type\":2"));
        assert!(text.contains("\"type\":null"));
    }

    #[test]
    fn query_uses_the_projection() {
        // Without it the output cannot be parsed (see the module docs).
        assert_eq!(
            &QUERY_PHONES_ARGS[QUERY_PHONES_ARGS.len() - 2..],
            &["--projection", "display_name:data1:data2:data3:data4"]
        );
    }
}
