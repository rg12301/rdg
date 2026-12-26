//! Registers every full-colour logo in `assets/color/` (see `THIRD_PARTY_LICENSES.md`):
//! each `<key>.svg` becomes an entry of `COLOR_ICONS`, so adding a logo is just adding
//! the file. What is embedded is a copy with its path data at two decimals, which is 1/12,800
//! of a logo's width.

use std::fs;
use std::path::Path;

#[path = "src/path_data.rs"]
mod path_data;

fn main() {
    let dir = Path::new("assets/color");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut keys: Vec<String> = fs::read_dir(dir)
        .expect("assets/color")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            (p.extension()? == "svg").then(|| p.file_stem()?.to_str().map(str::to_owned))?
        })
        .collect();
    keys.sort();
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let out_dir = Path::new(&out_dir);
    fs::create_dir_all(out_dir.join("color")).unwrap();
    let mut out = String::from("/// `(key, standalone SVG document)` for every full-colour logo, sorted by key.\n");
    out.push_str("pub static COLOR_ICONS: &[(&str, &str)] = &[\n");
    for k in &keys {
        println!("cargo:rerun-if-changed=assets/color/{k}.svg");
        let svg = fs::read_to_string(dir.join(format!("{k}.svg"))).unwrap();
        fs::write(out_dir.join(format!("color/{k}.svg")), path_data::round_svg(&svg)).unwrap();
        out.push_str(&format!(
            "    ({k:?}, include_str!(concat!(env!(\"OUT_DIR\"), \"/color/{k}.svg\"))),\n"
        ));
    }
    out.push_str("];\n");
    fs::write(out_dir.join("color_icons.rs"), out).unwrap();
}
