use std::fmt;

/// Something wrong in a building or equipment folder, with the place to correct it.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// The file in the building folder, for example `rooms.json`. For equipment,
    /// with its folder: `ahu/equipment.json`.
    pub file: String,
    /// The path to the field, for example `rooms[0].size.width_m`. Empty when
    /// the problem is the file itself.
    pub field: String,
    pub message: String,
}

impl Problem {
    pub(crate) fn new(file: &str, field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.file)?;
        if !self.field.is_empty() {
            write!(f, "{}: ", self.field)?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}
