//! Writes the JSON Schemas of the building files to `buildings/schema/`, and that
//! of the equipment file to `equipment/schema/`.

use std::path::Path;

fn main() -> std::io::Result<()> {
    write("buildings/schema", bsim_core::model::file::schemas())?;
    write("equipment/schema", vec![bsim_core::equipment::schema()])
}

fn write(folder: &str, schemas: Vec<(String, String)>) -> std::io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let folder = root.join(folder);
    std::fs::create_dir_all(&folder)?;
    for (name, content) in schemas {
        std::fs::write(folder.join(name), content)?;
    }
    Ok(())
}
