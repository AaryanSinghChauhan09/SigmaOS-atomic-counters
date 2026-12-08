#![forbid(unsafe_code)]
use atomic_counters::*;

fn main() {
    let kver = std::process::Command::new("uname")
        .arg("-r")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let cfg = std::fs::read_to_string(format!("/boot/config-{kver}")).unwrap_or_default();
    let opts = parse_config(&cfg);
    println!("kernel: {kver} — {} config options", opts.len());
    let r = evaluate(&opts);
    println!("hardening score: {}/100", score(&r));
    for c in &r {
        println!(
            "  [{}] {} — {}",
            if c.pass { "PASS" } else { "FAIL" },
            c.name,
            c.desc
        );
    }
    for f in findings(&r) {
        println!("finding: {f}");
    }
}
