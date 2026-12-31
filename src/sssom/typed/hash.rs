//! What identifies a mapping: a hash of all it says but its own identifier and its
//! cardinality, and one of what it maps to what.

use super::{Mapping, Of, Value};
use crate::cmd::config_check::sha256_hex;
use crate::emulation::Behaviour;

/// The mapping as one text, in which each slot stands behind its name and every text behind its
/// length.
fn spelled(mapping: &Mapping) -> String {
    let text = |text: &str| format!("{}:{text}", text.encode_utf16().count());
    let mut out = String::from("(7:mapping(");
    for (at, value) in mapping.slots.iter() {
        let name = Of::Mapping.at(at).name;
        if matches!(name, "record_id" | "mapping_cardinality") {
            continue;
        }
        out.push_str(&match value {
            Value::Text(said) => format!("({}{})", text(name), text(said)),
            Value::Number(number) => format!("({}{})", text(name), text(&super::write::number(*number))),
            Value::List(items) => {
                let mut items: Vec<&String> = items.iter().collect();
                items.sort_by(|a, b| super::by_utf16(a, b));
                format!("({}({}))", text(name), items.into_iter().map(|item| text(item)).collect::<String>())
            }
        });
    }
    if let Some(extensions) = &mapping.extensions {
        let each = extensions.iter().map(|(property, extension)| format!("({}{})", text(property), text(&extension.text)));
        out.push_str(&format!("(10:extensions({}))", each.collect::<String>()));
    }
    out.push_str("))");
    out
}

/// The hash `%{hash}` is: 64 bits in ODK 1.7, and the longer one in the releases before it.
pub fn hash(mapping: &Mapping) -> String {
    if Behaviour::SssomJavaOf1_6_1.is_reproduced() {
        return long_hash(mapping);
    }
    let hash = spelled(mapping).bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        // A byte is a number from -128 on.
        (hash ^ i64::from(byte as i8) as u64).wrapping_mul(0x100_0000_01b3)
    });
    hash.to_le_bytes().iter().map(|byte| format!("{byte:02X}")).collect()
}

/// The hash `%{legacy_hash}` is, of 256 bits in 52 letters and digits.
pub fn long_hash(mapping: &Mapping) -> String {
    const DIGITS: &[u8; 32] = b"ybndrfg8ejkmcpqxot1uwisza345h769";
    let hex = sha256_hex(spelled(mapping).as_bytes());
    let bits: String = hex.chars().map(|digit| format!("{:04b}", digit.to_digit(16).unwrap_or(0))).collect();
    let five = |start: usize| (0..5).fold(0, |value, at| value * 2 + usize::from(bits.as_bytes().get(start + at) == Some(&b'1')));
    (0..bits.len()).step_by(5).map(|start| DIGITS[five(start)] as char).collect()
}

/// The identifier that two mappings have which map one subject to one object by one predicate.
pub fn sameness(mapping: &Mapping) -> String {
    let [subject, predicate, object] = ["subject_id", "predicate_id", "object_id"].map(|slot| mapping.text(slot).unwrap_or("null"));
    let denied = if mapping.get("predicate_modifier").is_some() { "~" } else { "" };
    format!("mapping:{}{denied}", sha256_hex(format!("{subject} {predicate} {object}").as_bytes()))
}
