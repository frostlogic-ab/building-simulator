//! Writes the JSON Schemas of the building files to `buildings/schema/`.

use std::path::Path;

fn main() -> std::io::Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../buildings/schema");
    std::fs::create_dir_all(&folder)?;
    for (name, content) in bsim_core::model::file::schemas() {
        std::fs::write(folder.join(name), content)?;
    }
    Ok(())
}
