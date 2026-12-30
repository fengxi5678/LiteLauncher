use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.rc");
    println!("cargo:rerun-if-changed=assets/litelauncher.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let object = out.join(if msvc { "icon.res" } else { "icon.o" });
    let status = if msvc {
        Command::new("rc.exe").arg("/nologo").arg("/fo").arg(&object)
            .arg("assets/icon.rc").status()
    } else {
        Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()))
            .args(["-i", "assets/icon.rc", "-O", "coff", "-o"])
            .arg(&object).status()
    }.expect("Windows resource compiler must be installed");
    assert!(status.success(), "failed to compile application icon");
    println!("cargo:rustc-link-arg-bins={}", object.display());
}
