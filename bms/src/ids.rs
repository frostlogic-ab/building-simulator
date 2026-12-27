//! How what is found on a network is called in a project.

/// A name as an id of the project: small letters and digits with `-` between them. It is
/// `otherwise` when nothing is left.
pub(crate) fn id(name: &str, otherwise: &str) -> String {
    let mut id = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    match id.trim_end_matches('-') {
        "" => otherwise.to_owned(),
        id => id.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::id;

    #[test]
    fn a_name_becomes_an_id() {
        assert_eq!(id("room-unit-1", "x"), "room-unit-1");
        assert_eq!(id("Zone 3 / Temp (°C)", "x"), "zone-3-temp-c");
        assert_eq!(id("--", "device-7"), "device-7");
    }
}
