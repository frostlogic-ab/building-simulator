//! Writes the TypeScript types of the local API to `app/src/shared/api.ts`.

use std::path::Path;

fn main() -> std::io::Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src/shared");
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("api.ts"), bsim_core::api::typescript())
}
