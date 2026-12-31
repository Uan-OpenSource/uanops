//! `uanops`: desktop app, CLI, daemon, agent and MCP in one binary.
//! GUI is the default when built with the `gui` feature; everything else works headless.
#![cfg_attr(all(windows, feature = "gui", not(debug_assertions)), windows_subsystem = "windows")]

mod cli;
#[cfg(feature = "gui")]
mod gui;
#[cfg(feature = "gui")]
mod launch;
#[cfg(feature = "gui")]
mod live;
mod spike;
#[cfg(feature = "gui")]
mod place;
#[cfg(feature = "gui")]
mod term;
#[cfg(feature = "gui")]
mod ui;

/// The Linux build of this program, when `tools/build-windows.sh` put one inside.
/// A `static`, because a `const` this size is copied into the program at every use.
static AGENT: Option<&[u8]> = include!(concat!(env!("OUT_DIR"), "/agent.rs"));

/// Ends the program with everything it started, except the servers.
fn leave(code: i32) -> ! {
    #[cfg(windows)]
    uanops_core::host::finish_starts();
    std::process::exit(code)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Not for what other programs start, which would end with that terminal.
    #[cfg(windows)]
    if !matches!(args.first().map(String::as_str), None | Some("gui" | "agent")) {
        uanops_core::host::join_terminal();
    }
    match args.first().map(String::as_str) {
        // Holds a WSL distro open while servers run in it.
        #[cfg(unix)]
        Some("agent") if args.get(1).is_some_and(|a| a == "--keep-awake") => {
            let dir = uanops_core::store::data_dir().map(|d| d.join("run"));
            let host = uanops_core::host::LocalHost::new();
            if let Err(e) = dir.and_then(|d| uanops_core::agent::keep_awake(&host, &d, std::time::Duration::from_secs(10))) {
                eprintln!("agent: {e}");
                std::process::exit(1);
            }
        }
        // Lets a server end by itself; see `uanops_core::host::interrupt`.
        #[cfg(windows)]
        Some("agent") if args.get(1).is_some_and(|a| a == "--interrupt") => {
            let pids: Vec<u32> = args[2..].iter().filter_map(|p| p.parse().ok()).collect();
            std::process::exit(!uanops_core::host::interrupt(&pids) as i32);
        }
        Some("agent") => {
            // `uanops agent --stdio`: serve host operations on stdin/stdout.
            let host = uanops_core::host::LocalHost::new();
            if let Err(e) = uanops_core::agent::serve(std::io::stdin().lock(), std::io::stdout(), host) {
                eprintln!("agent: {e}");
                std::process::exit(1);
            }
        }
        Some("check") => leave(cli::main(cli::check, &args[1..])),
        Some("tidy") => leave(cli::main(cli::tidy, &args[1..])),
        Some("mcp") => leave(cli::main(cli::mcp, &args[1..])),
        Some("projects") => leave(cli::main(cli::projects, &args[1..])),
        Some("patches") => leave(cli::main(cli::patches, &args[1..])),
        Some("tools") => leave(cli::main(cli::tools, &args[1..])),
        Some("packages") => leave(cli::main(cli::packages_verb, &args[1..])),
        Some("activity") => leave(cli::main(cli::activity, &args[1..])),
        Some("notifications") => leave(cli::main(cli::notifications, &args[1..])),
        Some("release") => leave(cli::main(cli::release, &args[1..])),
        Some("settings") => leave(cli::main(cli::settings, &args[1..])),
        Some("vercel") => leave(cli::main(cli::vercel, &args[1..])),
        Some("schedule") => leave(cli::main(cli::schedule, &args[1..])),
        Some("hosts") => leave(cli::main(cli::hosts, &args[1..])),
        Some("help" | "--help" | "-h") => println!("{}", cli::USAGE),
        Some("version" | "--version" | "-V") => println!("{} {}", uanops_core::SLUG, uanops_core::VERSION),
        Some("spike") => leave(spike::run(&args[1..])),
        #[cfg(feature = "gui")]
        None | Some("gui") => gui::run(),
        // Rune flags (`--scene`, `--snap`, `--tree`) go straight to the window code.
        #[cfg(feature = "gui")]
        Some(a) if a.starts_with("--") => gui::run(),
        _ => {
            eprintln!("{}", cli::USAGE);
            std::process::exit(2);
        }
    }
    leave(0);
}
