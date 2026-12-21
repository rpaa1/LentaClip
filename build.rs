use std::{env, path::PathBuf, process::Command};
fn main() {
    for file in ["lenta.ico", "lenta.rc"] {
        println!("cargo:rerun-if-changed={file}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let default = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join("Windows Kits/10/bin");
    let path = std::fs::read_dir(default)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    let res = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("lenta.res");
    let ok = Command::new(path)
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("lenta.rc")
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning=Windows SDK resource compiler missing, building without embedded file icon");
    }
}
