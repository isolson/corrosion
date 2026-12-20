use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=web");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("web");
    // Remove stale assets when a file is renamed or deleted.
    if out.exists() {
        fs::remove_dir_all(&out)?;
    }
    fs::create_dir(&out)?;
    for entry in fs::read_dir("web")? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "index.html" {
            continue;
        }
        if !cfg!(feature = "live-tv")
            && matches!(name.to_str(), Some("live.js" | "hls.js" | "hls.LICENSE"))
        {
            continue;
        }
        fs::copy(entry.path(), out.join(name))?;
    }
    Ok(())
}
