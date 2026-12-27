//! `UANOPS_AGENT=<path>` bakes the Linux agent into the program, so the Windows exe can install it into WSL distros.
use std::path::{Path, PathBuf};

/// The icon and the version that Explorer and the taskbar show.
fn resources() {
    println!("cargo::rerun-if-changed=assets/uanops.rc");
    println!("cargo::rerun-if-changed=assets/logo/uanops.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut numbers = version.split(['.', '-', '+']).map(|p| p.parse::<u16>().unwrap_or(0)).chain(std::iter::repeat(0));
    let quad = [(); 3].map(|_| numbers.next().unwrap().to_string()).join(",") + ",0";
    let icon = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/logo/uanops.ico");
    let text = std::fs::read_to_string("assets/uanops.rc").unwrap().replace("@ICON@", &icon.to_string_lossy().replace('\\', "/")).replace("@QUAD@", &quad).replace("@VER@", &version);
    let filled = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("uanops.rc");
    std::fs::write(&filled, text).unwrap();
    embed_resource::compile(filled, embed_resource::NONE).manifest_required().unwrap();
}

fn main() {
    resources();
    println!("cargo::rerun-if-env-changed=UANOPS_AGENT");
    let mut code = "None".to_string();
    if let Some(agent) = std::env::var_os("UANOPS_AGENT").filter(|v| !v.is_empty()) {
        let agent = Path::new(&agent).canonicalize().expect("UANOPS_AGENT must name an existing file");
        println!("cargo::rerun-if-changed={}", agent.display());
        code = format!("Some(include_bytes!({agent:?}))");
    }
    std::fs::write(Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("agent.rs"), code).unwrap();
}
