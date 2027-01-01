use std::path::PathBuf;
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    let roots = [
        std::env::var("WindowsSdkDir").map(PathBuf::from).ok(),
        Some(PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10")),
    ];
    let mut best: Option<(u64, PathBuf)> = None;
    for root in roots.into_iter().flatten() {
        let bin = root.join("bin");
        let Ok(rd) = std::fs::read_dir(&bin) else { continue };
        for e in rd.flatten() {
            let rc = e.path().join("x64").join("rc.exe");
            if rc.exists() {
                let ver: u64 = e.file_name().to_string_lossy().split('.').filter_map(|p| p.parse::<u64>().ok()).fold(0, |a, b| a * 1000 + b);
                if best.as_ref().map_or(true, |(v, _)| ver > *v) {
                    best = Some((ver, rc));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn main() {
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let res = out.join("app.res");
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found; exe icon resource skipped");
        return;
    };
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let status = Command::new(rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(manifest.join("resources.rc"))
        .current_dir(&manifest)
        .status();
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg={}", res.display()),
        other => println!("cargo:warning=rc.exe failed: {other:?}"),
    }
}
