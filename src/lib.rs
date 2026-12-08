#![forbid(unsafe_code)]
//! SigmaOS-atomic-counters — kernel atomic/REFCOUNT hardening audit.
//!
//! Parses /boot/config-* for atomic-related options (DEBUG_ATOMIC,
//! ATOMIC64_SELFTEST, REFCOUNT_FULL, LIST_HARDENED, FORTIFY_SOURCE,
//! HARDENED_USERCOPY, SLAB_FREELIST_HARDENED) and scores the
//! hardening posture for atomic-counter correctness.

/// A config option with its state.
#[derive(Debug, Clone, PartialEq)]
pub struct Opt {
    pub name: String,
    pub state: OptState, // y / m / not set
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptState {
    Y,
    M,
    NotSet,
}

/// Parse kernel config text into option map.
pub fn parse_config(text: &str) -> Vec<Opt> {
    text.lines()
        .map(str::trim)
        .filter_map(|l| {
            if let Some(comment) = l.strip_prefix("# ") {
                // "# CONFIG_X is not set"
                let name = comment.strip_suffix(" is not set")?;
                Some(Opt {
                    name: name.to_string(),
                    state: OptState::NotSet,
                })
            } else if let Some(rest) = l.strip_prefix("CONFIG_") {
                let (name, val) = rest.split_once('=').unwrap_or((rest, ""));
                let state = match val {
                    "y" => OptState::Y,
                    "m" => OptState::M,
                    _ => OptState::NotSet,
                };
                Some(Opt {
                    name: format!("CONFIG_{name}"),
                    state,
                })
            } else {
                None
            }
        })
        .collect()
}

/// Look up an option's state.
pub fn get<'a>(opts: &'a [Opt], name: &str) -> Option<&'a Opt> {
    opts.iter().find(|o| o.name == name)
}

/// Hardening checks we care about for atomic-counter safety.
pub const CHECKS: &[(&str, &str, bool)] = &[
    // (config name, description, want_enabled)
    (
        "CONFIG_DEBUG_ATOMIC",
        "atomic op debugging (sleep-in-atomic detection)",
        false,
    ),
    (
        "CONFIG_DEBUG_ATOMIC_SLEEP",
        "sleep-in-atomic detection",
        false,
    ),
    ("CONFIG_DEBUG_LIST", "linked-list corruption checks", false),
    (
        "CONFIG_ATOMIC64_SELFTEST",
        "atomic64 self-test at boot",
        false,
    ),
    (
        "CONFIG_BUG_ON_DATA_CORRUPTION",
        "BUG on list/refcount corruption",
        false,
    ),
    (
        "CONFIG_SLAB_FREELIST_HARDENED",
        "slab freelist pointer hardening",
        true,
    ),
    (
        "CONFIG_SLAB_FREELIST_RANDOM",
        "slab freelist randomization",
        true,
    ),
    ("CONFIG_FORTIFY_SOURCE", "compile-time buffer checks", true),
    ("CONFIG_HARDENED_USERCOPY", "usercopy bounds checks", true),
    ("CONFIG_LIST_HARDENED", "list pointer hardening", true),
    ("CONFIG_VMAP_STACK", "vmalloc'd kernel stacks", true),
    ("CONFIG_STACKPROTECTOR", "stack canaries", true),
    (
        "CONFIG_STACKPROTECTOR_STRONG",
        "strong stack canaries",
        true,
    ),
    (
        "CONFIG_INIT_ON_ALLOC_DEFAULT_ON",
        "init-on-alloc (kills stale data)",
        true,
    ),
    ("CONFIG_INIT_ON_FREE_DEFAULT_ON", "init-on-free", true),
];

/// Per-check result.
pub struct CheckResult {
    pub name: &'static str,
    pub desc: &'static str,
    pub enabled: bool,
    pub wanted: bool, // production wants enabled=true for hardening opts
    pub pass: bool,
}

/// Evaluate all checks.
pub fn evaluate(opts: &[Opt]) -> Vec<CheckResult> {
    CHECKS
        .iter()
        .map(|(name, desc, want)| {
            let enabled = matches!(
                get(opts, name).map(|o| o.state),
                Some(OptState::Y | OptState::M)
            );
            CheckResult {
                name,
                desc,
                enabled,
                wanted: *want,
                pass: enabled == *want,
            }
        })
        .collect()
}

/// Score: fraction of checks passing (0-100).
pub fn score(results: &[CheckResult]) -> u32 {
    if results.is_empty() {
        return 0;
    }
    let pass = results.iter().filter(|r| r.pass).count();
    (pass * 100 / results.len()) as u32
}

/// Findings: notable gaps.
pub fn findings(results: &[CheckResult]) -> Vec<String> {
    results
        .iter()
        .filter(|r| !r.pass)
        .map(|r| {
            if r.wanted {
                format!(
                    "{} disabled — {} (recommended for hardening)",
                    r.name, r.desc
                )
            } else {
                format!(
                    "{} enabled — {} (debug option on in production)",
                    r.name, r.desc
                )
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_states() {
        let opts = parse_config(
            "CONFIG_FORTIFY_SOURCE=y\n# CONFIG_DEBUG_ATOMIC is not set\nCONFIG_SLUB_DEBUG_ON=m\n",
        );
        assert_eq!(
            get(&opts, "CONFIG_FORTIFY_SOURCE").unwrap().state,
            OptState::Y
        );
        assert_eq!(
            get(&opts, "CONFIG_DEBUG_ATOMIC").unwrap().state,
            OptState::NotSet
        );
        assert_eq!(
            get(&opts, "CONFIG_SLUB_DEBUG_ON").unwrap().state,
            OptState::M
        );
    }

    #[test]
    fn evaluate_score() {
        let opts = parse_config(
            "CONFIG_SLAB_FREELIST_HARDENED=y\nCONFIG_FORTIFY_SOURCE=y\nCONFIG_HARDENED_USERCOPY=y\nCONFIG_LIST_HARDENED=y\nCONFIG_VMAP_STACK=y\nCONFIG_STACKPROTECTOR=y\nCONFIG_STACKPROTECTOR_STRONG=y\nCONFIG_INIT_ON_ALLOC_DEFAULT_ON=y\nCONFIG_INIT_ON_FREE_DEFAULT_ON=y\nCONFIG_SLAB_FREELIST_RANDOM=y\n",
        );
        let r = evaluate(&opts);
        assert!(score(&r) > 50);
        // DEBUG_ATOMIC not set → pass (we want it off)
        assert!(
            r.iter()
                .find(|x| x.name == "CONFIG_DEBUG_ATOMIC")
                .unwrap()
                .pass
        );
    }

    #[test]
    fn debug_on_fails() {
        let opts = parse_config("CONFIG_DEBUG_ATOMIC=y\n");
        let r = evaluate(&opts);
        let d = r.iter().find(|x| x.name == "CONFIG_DEBUG_ATOMIC").unwrap();
        assert!(!d.pass);
        assert!(findings(&r).iter().any(|s| s.contains("debug option on")));
    }
}
