//! Exercises a real WSL agent end to end and prints a report. Remove once `hosts doctor` covers it.
use uanops_core::host::{Cancel, Host, LocalHost, Run, Service, wsl};
use std::time::{Duration, Instant};

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// Polls until `f` holds; returns whether it did and how long it took.
fn wait_for(limit: Duration, f: impl Fn() -> bool) -> (bool, f64) {
    let t = Instant::now();
    while !f() {
        if t.elapsed() >= limit {
            return (false, ms(t));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    (true, ms(t))
}

pub fn run(args: &[String]) -> i32 {
    let (Some("wsl"), Some(agent)) = (args.first().map(String::as_str), crate::AGENT) else {
        eprintln!("usage: uanops spike wsl [--distro D], in a build made with UANOPS_AGENT");
        return 2;
    };
    let distro = flag(args, "--distro").unwrap_or_else(|| "Ubuntu-24.04".into());
    println!("hub: os={} version={}", std::env::consts::OS, uanops_core::VERSION);
    let mut fails = 0;
    let mut check = |name: &str, ok: bool, detail: String| {
        println!("[{}] {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        fails += !ok as i32;
    };
    match checks(&distro, agent, &mut check) {
        Ok(()) => println!("\n{fails} check(s) failed"),
        Err(e) => {
            println!("[FAIL] stopped early: {e}");
            return 1;
        }
    }
    (fails > 0) as i32
}

fn checks(distro: &str, agent: &'static [u8], check: &mut dyn FnMut(&str, bool, String)) -> Result<(), String> {
    let hub = LocalHost::new();
    let none = Cancel::default();
    let sh = |script: &str| Run::new(["sh", "-c", script]);
    let second = Duration::from_secs(1);

    let t = Instant::now();
    let a = wsl::connect(distro, agent)?;
    check("connect, matching version", a.hello().os == "linux", format!("{:.0} ms {:?}", ms(t), a.hello()));

    let mut lat = Vec::new();
    for _ in 0..50 {
        let t = Instant::now();
        a.is_dir("/")?;
        lat.push(ms(t));
    }
    lat.sort_by(f64::total_cmp);
    check("50 round trips", lat[25] < 50.0, format!("p50 {:.2} ms, max {:.2} ms", lat[25], lat[49]));

    let out = a.run(&sh("uname -s; pwd").cwd("/tmp"), &none)?;
    check("run in a Linux folder", out.stdout == "Linux\n/tmp\n", format!("{:?}", out.stdout));
    let out = a.run(&Run::new(["node", "--version"]), &none)?;
    check("node found through the login environment", out.ok(), format!("{:?}", out.stdout));
    check("read a file", a.read_file("/etc/os-release")?.contains("NAME="), "/etc/os-release".into());

    let quick = std::thread::scope(|s| {
        let slow = s.spawn(|| a.run(&sh("sleep 2"), &none));
        std::thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        let r = a.run(&sh("true"), &none);
        let quick = ms(t);
        slow.join().unwrap().and(r).map(|_| quick)
    })?;
    check("a slow command does not block others", quick < 1000.0, format!("{quick:.0} ms beside a 2 s command"));
    let t = Instant::now();
    let out = a.run(&sh("sleep 30").timeout(Duration::from_millis(300)), &none)?;
    check("timeout", ms(t) < 3000.0 && !out.ok(), format!("{:?} after {:.0} ms", out.end, ms(t)));

    let serve = |id: &str, port: u16, before: &str| Service { build: None, production: false,
        id: id.into(), command: format!("{before}python3 -m http.server $PORT --bind 127.0.0.1 & wait"), cwd: "/tmp".into(), port, env: Default::default(),
    };
    for (id, port, before) in [("uanops-check-plain", 38455u16, ""), ("uanops-check-stubborn", 38456, "trap '' TERM; ")] {
        a.start(&serve(id, port, before))?;
        let (up, _) = wait_for(second * 5, || a.port_open(port) == Ok(true));
        let (seen, lag) = wait_for(second * 10, || hub.port_open(port) == Ok(true));
        check(&format!("{id} reachable from here"), up && seen, format!("{lag:.0} ms after the agent saw it"));
        let k = a.stop(id, second)?;
        // The host's own view decides; the hub's can lag.
        check(&format!("{id} stopped, port free"), !a.port_open(port)? && k.forced != before.is_empty(), format!("{k:?}"));
    }

    let id = "uanops-check-survivor";
    a.start(&serve(id, 38457, ""))?;
    wait_for(second * 5, || a.port_open(38457) == Ok(true));
    drop(a);
    let b = wsl::connect(distro, agent)?;
    let state = b.services()?.into_iter().find(|s| s.id == id);
    let alive = state.is_some_and(|s| s.alive && s.memory_kb > 0) && b.port_open(38457)?;
    let log = b.log(id, 4096)?;
    b.stop(id, second)?;
    check("server outlives the agent; a new one sees, reads and stops it", alive && log.starts_with("$ ") && !b.port_open(38457)?, format!("alive={alive}"));
    let dir = b.hello().data_dir.clone().unwrap_or_default();
    b.run(&sh(&format!("rm -f '{dir}'/run/uanops-check-* '{dir}'/logs/uanops-check-*")), &none)?;
    Ok(())
}
