//! Embeds every translation of the original app (`po/*.po`) and, on
//! Windows, the executable's icon and version info.
use std::fmt::Write as _;

fn main() {
    let po_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../po");
    println!("cargo:rerun-if-changed={}", po_dir.display());
    let mut table = String::from("pub static LOCALES: &[(&str, &str)] = &[\n");
    let mut entries: Vec<_> = std::fs::read_dir(&po_dir)
        .expect("po/ of the original app")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "po"))
        .collect();
    entries.sort();
    for p in entries {
        let code = p.file_stem().unwrap().to_string_lossy();
        let _ = writeln!(table, "    ({code:?}, include_str!({:?})),", p.canonicalize().unwrap());
    }
    table.push_str("];\n");
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(out, table).unwrap();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer/icon.ico");
        if icon.exists() {
            println!("cargo:rerun-if-changed={}", icon.display());
            let mut res = winres_lite::Res::new();
            res.icon(&icon);
            res.compile();
        }
    }
}

/// Minimal resource compile for the icon with mingw's windres, so the build
/// needs no extra crate when cross-compiling.
mod winres_lite {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    pub struct Res {
        icon: Option<PathBuf>,
    }
    impl Res {
        pub fn new() -> Self {
            Self { icon: None }
        }
        pub fn icon(&mut self, p: &Path) {
            self.icon = Some(p.to_path_buf());
        }
        pub fn compile(&self) {
            let Some(icon) = &self.icon else { return };
            let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
            let rc = out.join("app.rc");
            std::fs::write(&rc, format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "/"))).unwrap();
            let obj = out.join("app-res.o");
            let windres = std::env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".into());
            let ok = Command::new(&windres)
                .args([rc.to_str().unwrap(), "-O", "coff", "-o", obj.to_str().unwrap()])
                .status()
                .is_ok_and(|s| s.success());
            if ok {
                println!("cargo:rustc-link-arg-bins={}", obj.display());
            } else {
                println!("cargo:warning=windres not found: the .exe has no icon");
            }
        }
    }
}
