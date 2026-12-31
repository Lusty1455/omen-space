use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// Path to the configured source checkout written by `setup.sh`.
pub const REPO_PATH_FILE: &str = "/etc/omen-space/repo_path";

/// Root-owned copy updates are built from when the configured checkout isn't
/// root-only (e.g. a user's clone in `/home`).
pub const CACHE_REPO: &str = "/var/cache/omen-space/repo";
pub const OFFICIAL_REPO_URL: &str = "https://github.com/omenspace/omen-space.git";

/// Paths whose ownership and permissions determine whether running `setup.sh`
/// or `driver/setup.sh` from `repo` as root is safe from non-root tampering.
pub fn sensitive_paths(repo: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = repo.ancestors().map(Path::to_path_buf).collect();
    v.reverse();
    for rel in [
        "setup.sh",
        "driver",
        "driver/setup.sh",
        ".git",
        ".git/config",
        ".git/hooks",
    ] {
        v.push(repo.join(rel));
    }
    v
}

/// First `(path, uid, mode)` that someone other than root could change.
/// Missing entries (`None`) are fine.
pub fn trust_issue(entries: &[(PathBuf, Option<(u32, u32)>)]) -> Option<String> {
    for (p, meta) in entries {
        let Some((uid, mode)) = meta else { continue };
        if *uid != 0 {
            return Some(format!("{} is owned by uid {uid}", p.display()));
        }
        // Group/other writable (sticky dirs like /tmp don't protect a subtree
        // from its owner, so they don't count as safe either). Linux symlinks
        // also carry mode 0o777 and are rejected here.
        if mode & 0o022 != 0 {
            return Some(format!("{} is writable by other users", p.display()));
        }
    }
    None
}

#[cfg(unix)]
fn check_repo_trust(repo: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;

    if !repo.is_absolute()
        || repo
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Some(format!(
            "{} is not a normalized absolute path",
            repo.display()
        ));
    }

    let mut entries = Vec::new();
    for p in sensitive_paths(repo) {
        match std::fs::symlink_metadata(&p) {
            Ok(m) => {
                if m.file_type().is_symlink() {
                    return Some(format!("{} is a symlink", p.display()));
                }
                entries.push((p, Some((m.uid(), m.mode()))));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                entries.push((p, None));
            }
            Err(e) => {
                return Some(format!("cannot inspect {}: {e}", p.display()));
            }
        }
    }
    trust_issue(&entries)
}

#[cfg(not(unix))]
fn check_repo_trust(_repo: &Path) -> Option<String> {
    Some("unsupported platform".to_string())
}

/// Returns `None` only when `repo` (its ancestors, `setup.sh`, `driver`, and
/// `.git` hooks/config) cannot be altered by any non-root user.
pub fn repo_trust_issue(repo: &Path) -> Option<String> {
    check_repo_trust(repo)
}

/// Where the next update will be built from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateSource {
    /// Configured checkout (`/etc/omen-space/repo_path`), if any.
    pub configured: Option<String>,
    /// Why the configured checkout isn't used, if it isn't.
    pub untrusted_reason: Option<String>,
    /// The directory whose `setup.sh` will run.
    pub path: String,
}

/// Resolve the update source from `repo_path_file`, falling back to `CACHE_REPO`
/// whenever no checkout is configured or the configured checkout is not root-only.
pub fn update_source_from(repo_path_file: &Path) -> UpdateSource {
    let configured = std::fs::read_to_string(repo_path_file)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && Path::new(s).join("setup.sh").exists());
    let reason = match &configured {
        Some(c) => repo_trust_issue(Path::new(c)),
        None => Some("no checkout configured".to_string()),
    };
    let path = match (&configured, &reason) {
        (Some(c), None) => c.clone(),
        _ => CACHE_REPO.to_string(),
    };
    UpdateSource {
        configured,
        untrusted_reason: reason,
        path,
    }
}

pub fn update_source() -> UpdateSource {
    update_source_from(Path::new(REPO_PATH_FILE))
}

/// Shell run as root to update from the root-owned copy (`CACHE_REPO`).
/// Contains only compiled-in constants: nothing in it comes from a user-writable
/// file. `OMEN_EXPECTED_COMMIT` is verified by `setup.sh` after fetching.
pub fn cache_update_script(from_gui: bool) -> String {
    let mode_flag = if from_gui {
        "--from-gui"
    } else {
        "--non-interactive"
    };
    format!(
        r#"set -eu
umask 022
C={cache}
check_root_only() {{
    local p="$1"
    [ -e "$p" ] || [ -L "$p" ] || return 0
    [ ! -L "$p" ] || {{ echo "ERROR: $p is a symlink; refusing to update from it." >&2; exit 1; }}
    local u m
    u=$(stat -c %u "$p")
    m=$(stat -c %a "$p")
    [ "$u" = 0 ] && [ $(( 8#$m & 022 )) -eq 0 ] || {{ echo "ERROR: $p is not root-only; refusing to update from it." >&2; exit 1; }}
}}
p="$C"
while :; do
    check_root_only "$p"
    [ "$p" = "/" ] && break
    p=$(dirname "$p")
done
mkdir -p "$(dirname "$C")"
if [ ! -d "$C/.git" ]; then
    git -c core.hooksPath=/dev/null clone --depth 1 {url} "$C"
fi
for p in "$C" "$C/setup.sh" "$C/driver" "$C/driver/setup.sh" "$C/.git" "$C/.git/config" "$C/.git/hooks"; do
    check_root_only "$p"
done
exec bash "$C/setup.sh" update {mode_flag}
"#,
        cache = CACHE_REPO,
        url = OFFICIAL_REPO_URL,
        mode_flag = mode_flag,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_rules() {
        let e = |p: &str, m: Option<(u32, u32)>| (PathBuf::from(p), m);
        let root_ok = [
            e("/", Some((0, 0o40755))),
            e("/var/cache/omen-space/repo", Some((0, 0o40755))),
            e("/var/cache/omen-space/repo/setup.sh", Some((0, 0o100755))),
            e("/var/cache/omen-space/repo/.git/hooks", None),
        ];
        assert_eq!(trust_issue(&root_ok), None);
        let home = [
            e("/", Some((0, 0o40755))),
            e("/home/u", Some((1000, 0o40700))),
            e("/home/u/omen-space/setup.sh", Some((1000, 0o100755))),
        ];
        assert!(trust_issue(&home).is_some_and(|r| r.contains("uid 1000")));
        let tmp = [e("/tmp", Some((0, 0o41777)))];
        assert!(trust_issue(&tmp).is_some_and(|r| r.contains("writable")));
    }

    #[test]
    fn sensitive_paths_cover_ancestors_driver_and_git() {
        let v = sensitive_paths(Path::new("/home/u/omen-space"));
        let s: Vec<String> = v.iter().map(|p| p.display().to_string()).collect();
        assert_eq!(s[0], "/");
        assert!(s.contains(&"/home/u".to_string()));
        assert!(s.contains(&"/home/u/omen-space/setup.sh".to_string()));
        assert!(s.contains(&"/home/u/omen-space/driver/setup.sh".to_string()));
        assert!(s.contains(&"/home/u/omen-space/.git/config".to_string()));
    }

    #[test]
    fn reject_relative_and_parent_traversal_paths() {
        assert!(repo_trust_issue(Path::new("relative/repo")).is_some());
        assert!(repo_trust_issue(Path::new("/var/cache/../tmp/repo")).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn reject_symlink_checkout() {
        let tmp = std::env::temp_dir().join(format!("omen-symlink-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).ok();
        let target = tmp.join("real");
        let link = tmp.join("link");
        std::fs::create_dir_all(&target).ok();
        std::os::unix::fs::symlink(&target, &link).ok();
        assert!(repo_trust_issue(&link).is_some());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_source_falls_back_to_cache_for_user_checkout() {
        let tmp = std::env::temp_dir().join(format!("omen-upsrc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let repo = tmp.join("repo");
        std::fs::create_dir_all(&repo).ok();
        std::fs::write(repo.join("setup.sh"), "#!/bin/bash\n").ok();
        let repo_path_file = tmp.join("repo_path");
        std::fs::write(&repo_path_file, format!("{}\n", repo.display())).ok();

        let src = update_source_from(&repo_path_file);
        assert_eq!(src.configured.as_deref(), Some(repo.to_str().unwrap_or("")));
        assert!(src.untrusted_reason.is_some());
        assert_eq!(src.path, CACHE_REPO);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cache_script_is_fixed_for_both_modes() {
        for (from_gui, flag) in [(false, "--non-interactive"), (true, "--from-gui")] {
            let s = cache_update_script(from_gui);
            assert!(s.contains(CACHE_REPO));
            assert!(s.contains(OFFICIAL_REPO_URL));
            assert!(s.contains("core.hooksPath=/dev/null"));
            assert!(s.find("check_root_only \"$p\"").unwrap() < s.find("mkdir -p").unwrap());
            assert!(!s.contains("chmod "));
            assert!(!s.contains("rm -rf"));
            assert!(s.contains(flag));
            assert!(!s.contains("repo_path"));
        }
    }
}
