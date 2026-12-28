//! What the window needs from a Linux desktop. The program loads these libraries when it opens the window, so without
//! them it starts all the same and ends with an error, which nobody sees who started it from a menu.
use std::ffi::CString;
use std::process::{Command, Stdio};

/// The library, and its package for apt, dnf, pacman and zypper.
type Library = (&'static str, [&'static str; 4]);
const XKB: Library = ("libxkbcommon.so.0", ["libxkbcommon0", "libxkbcommon", "libxkbcommon", "libxkbcommon0"]);
const X11: [Library; 3] = [
    ("libxcb.so.1", ["libxcb1", "libxcb", "libxcb", "libxcb1"]),
    XKB,
    ("libxkbcommon-x11.so.0", ["libxkbcommon-x11-0", "libxkbcommon-x11", "libxkbcommon-x11", "libxkbcommon-x11-0"]),
];
const WAYLAND: [Library; 2] = [("libwayland-client.so.0", ["libwayland-client0", "libwayland-client", "wayland", "libwayland-client0"]), XKB];

fn there(library: &str) -> bool {
    let Ok(name) = CString::new(library) else { return false };
    // SAFETY: a plain library of the system, by its name. It stays loaded, because the window needs it next.
    unsafe { !libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL).is_null() }
}
fn set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| !v.is_empty())
}

/// Whether someone is logged in to a desktop here. A terminal on another computer has none.
pub fn here() -> bool {
    set("WAYLAND_DISPLAY") || set("DISPLAY")
}

/// What is missing for a window. One kind of desktop is enough; without any, it goes by X11.
fn lacking(wayland: bool, x11: bool, there: impl Fn(&str) -> bool) -> Vec<Library> {
    let gone = |all: &[Library]| all.iter().filter(|l| !there(l.0)).copied().collect::<Vec<_>>();
    match (wayland, x11) {
        (true, false) => gone(&WAYLAND),
        (true, true) if gone(&WAYLAND).is_empty() => Vec::new(),
        _ => gone(&X11),
    }
}

/// What to do about it, for the system that /etc/os-release describes.
fn remedy(gone: &[Library], system: &str) -> String {
    let like: Vec<&str> = system.lines().filter_map(|l| l.strip_prefix("ID=").or_else(|| l.strip_prefix("ID_LIKE=")))
        .flat_map(|v| v.trim_matches('"').split_whitespace()).collect();
    let known: [(&[&str], &str); 4] = [
        (&["debian", "ubuntu"], "sudo apt install"),
        (&["fedora", "rhel"], "sudo dnf install"),
        (&["arch"], "sudo pacman -S"),
        (&["suse", "opensuse"], "sudo zypper install"),
    ];
    match known.iter().enumerate().find(|(_, (ids, _))| ids.iter().any(|id| like.contains(id))) {
        Some((i, (_, install))) => format!("Install it with: {install} {}", gone.iter().map(|l| l.1[i]).collect::<Vec<_>>().join(" ")),
        None => format!("Install the package of your system that has {}.", gone.iter().map(|l| l.0).collect::<Vec<_>>().join(" and ")),
    }
}

/// Why the window cannot open, and what to do. None when nothing is missing.
pub fn trouble() -> Option<String> {
    let gone = lacking(set("WAYLAND_DISPLAY"), set("DISPLAY"), there);
    let system = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    (!gone.is_empty()).then(|| format!("{} missing. {}", match &gone[..] { [one] => format!("{} is", one.0), all => format!("{} are", all.iter().map(|l| l.0).collect::<Vec<_>>().join(" and ")) }, remedy(&gone, &system)))
}

/// Shows it on the desktop with whatever is there for that, for who started UanOps from a menu.
pub fn tell(title: &str, text: &str) {
    let ways: [(&str, Vec<&str>); 4] = [
        ("notify-send", vec!["--app-name=UanOps", "--urgency=critical", title, text]),
        ("zenity", vec!["--error", "--no-markup", "--title", title, "--text", text]),
        ("kdialog", vec!["--title", title, "--error", text]),
        ("xmessage", vec!["-title", title, text]),
    ];
    for (program, args) in ways {
        if Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_named_with_the_package_of_the_system() {
        let names = |w, x, have: &[&str]| lacking(w, x, |l| have.contains(&l)).iter().map(|l| l.0).collect::<Vec<_>>();
        let ubuntu = ["libxcb.so.1", "libxkbcommon.so.0"];
        assert_eq!(names(false, true, &ubuntu), ["libxkbcommon-x11.so.0"]);
        assert_eq!(names(false, false, &ubuntu), ["libxkbcommon-x11.so.0"]);
        let wayland = ["libwayland-client.so.0", "libxkbcommon.so.0"];
        assert!(names(true, true, &wayland).is_empty() && names(true, false, &wayland).is_empty());
        assert_eq!(names(true, false, &ubuntu), ["libwayland-client.so.0"]);
        // Wayland alone would not do, so X11 has to.
        assert_eq!(names(true, true, &["libxkbcommon.so.0"]), ["libxcb.so.1", "libxkbcommon-x11.so.0"]);

        let one = [X11[2]];
        for (system, says) in [
            ("NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n", "Install it with: sudo apt install libxkbcommon-x11-0"),
            ("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n", "Install it with: sudo apt install libxkbcommon-x11-0"),
            ("ID=fedora\n", "Install it with: sudo dnf install libxkbcommon-x11"),
            ("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n", "Install it with: sudo zypper install libxkbcommon-x11-0"),
            ("ID=arch\n", "Install it with: sudo pacman -S libxkbcommon-x11"),
            ("ID=void\n", "Install the package of your system that has libxkbcommon-x11.so.0."),
        ] {
            assert_eq!(remedy(&one, system), says);
        }
    }
}
