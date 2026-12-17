//! Per-run Git worktree isolation for parallel Agent runs.
//!
//! Each writable Agent run inside a Git repository receives its own worktree under
//! `<repo>/.git/glimpse-worktrees/agent-<short_id>` on branch `glimpse/agent-<short_id>` so
//! multiple Agents (and Agent Team members) can edit files, compile, and run tests simultaneously
//! without overwriting each other. When a run finishes, its changes are serialized and squash-merged
//! cleanly back into the main workspace; if a conflict occurs, the main workspace is left untouched
//! and the isolated branch/worktree is preserved for manual review.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Serializes merge-back operations into the main repository so concurrent Agent runs finishing at
/// the same instant never race on `.git/index.lock`.
static MERGE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorktreeLease {
    pub repo_root: PathBuf,
    pub worktree_path: PathBuf,
    /// Effective working directory inside `worktree_path` (equals `worktree_path` unless the user's
    /// configured workspace was a subdirectory of `repo_root`).
    pub effective_workspace: PathBuf,
    pub branch: String,
    pub base_commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeReport {
    NoChanges,
    Merged { files: Vec<String>, branch: String },
    Conflict { branch: String, worktree_path: PathBuf, files: Vec<String>, detail: String },
}

fn git_cmd(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn run_git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = git_cmd(dir)
        .args(args)
        .output()
        .map_err(|e| format!("无法执行 git：{e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        Err(format!("git {} 失败：{msg}", args.join(" ")))
    }
}

/// Returns the Git repository root if `workspace` is inside a Git repository with at least one commit.
pub fn repo_root(workspace: &Path) -> Option<PathBuf> {
    if !workspace.exists() {
        return None;
    }
    let top = run_git(workspace, &["rev-parse", "--show-toplevel"]).ok()?;
    let root = PathBuf::from(top);
    // An unborn repository (no commits yet) cannot spawn a worktree from HEAD.
    run_git(&root, &["rev-parse", "--verify", "HEAD"]).ok()?;
    Some(root)
}

/// Creates an isolated Git worktree for `run_id` inside `<repo>/.git/glimpse-worktrees/`.
/// Keeping it under `.git/` guarantees it stays on the same drive as the repository (never `C:`
/// when the repo is on another drive) and stays invisible to `git status`.
pub fn create(workspace: &Path, run_id: &str) -> Result<WorktreeLease, String> {
    let root = repo_root(workspace).ok_or_else(|| "工作区不是已初始化提交的 Git 仓库".to_string())?;
    let base_commit = run_git(&root, &["rev-parse", "HEAD"])?;
    let short: String = run_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    let suffix = if short.is_empty() { "run".to_string() } else { short };
    let branch = format!("glimpse/agent-{suffix}");
    let container = root.join(".git").join("glimpse-worktrees");
    std::fs::create_dir_all(&container).map_err(|e| format!("创建 worktree 目录失败：{e}"))?;
    let worktree_path = container.join(format!("agent-{suffix}"));

    if worktree_path.exists() {
        let _ = run_git(&root, &["worktree", "remove", "--force", &worktree_path.to_string_lossy()]);
    }
    let _ = run_git(&root, &["branch", "-D", &branch]);

    run_git(
        &root,
        &["worktree", "add", "-b", &branch, &worktree_path.to_string_lossy(), &base_commit],
    )?;

    // Preserve relative subfolder if `workspace` was a subdirectory of `root`.
    let rel = canonical_strip(&root, workspace);
    let effective_workspace = match rel {
        Some(sub) if !sub.as_os_str().is_empty() => worktree_path.join(sub),
        _ => worktree_path.clone(),
    };
    let _ = std::fs::create_dir_all(&effective_workspace);

    Ok(WorktreeLease {
        repo_root: root,
        worktree_path,
        effective_workspace,
        branch,
        base_commit,
    })
}

fn canonical_strip(root: &Path, target: &Path) -> Option<PathBuf> {
    let c_root = std::fs::canonicalize(root).ok()?;
    let c_target = std::fs::canonicalize(target).ok()?;
    c_target.strip_prefix(&c_root).ok().map(Path::to_path_buf)
}

/// Reattaches to an existing worktree saved in a checkpoint if it still exists on disk.
pub fn reattach(
    repo_root: &Path,
    worktree_path: &Path,
    workspace: &Path,
    branch: &str,
    base_commit: &str,
) -> Option<WorktreeLease> {
    if !worktree_path.is_dir() || !repo_root.is_dir() {
        return None;
    }
    let rel = canonical_strip(repo_root, workspace);
    let effective_workspace = match rel {
        Some(sub) if !sub.as_os_str().is_empty() => worktree_path.join(sub),
        _ => worktree_path.to_path_buf(),
    };
    Some(WorktreeLease {
        repo_root: repo_root.to_path_buf(),
        worktree_path: worktree_path.to_path_buf(),
        effective_workspace,
        branch: branch.to_string(),
        base_commit: base_commit.to_string(),
    })
}

/// Squash-merges the isolated worktree's changes back into `lease.repo_root` and cleans up the
/// worktree and branch when clean. On conflict, leaves `repo_root` uncorrupted and preserves the
/// isolated branch/worktree so nothing is lost.
pub fn merge_back(lease: &WorktreeLease) -> Result<MergeReport, String> {
    let _guard = MERGE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !lease.worktree_path.exists() {
        return Ok(MergeReport::NoChanges);
    }

    let porcelain = run_git(&lease.worktree_path, &["status", "--porcelain"])?;
    let commits_ahead: usize = run_git(
        &lease.worktree_path,
        &["rev-list", "--count", &format!("{}..HEAD", lease.base_commit)],
    )
    .ok()
    .and_then(|s| s.parse().ok())
    .unwrap_or(0);

    if porcelain.is_empty() && commits_ahead == 0 {
        cleanup(&lease.repo_root, &lease.worktree_path, &lease.branch);
        return Ok(MergeReport::NoChanges);
    }

    if !porcelain.is_empty() {
        run_git(&lease.worktree_path, &["add", "-A"])?;
        run_git(
            &lease.worktree_path,
            &[
                "-c",
                "user.name=Glimpse",
                "-c",
                "user.email=agent@glimpse.local",
                "commit",
                "-m",
                "glimpse-agent: isolated worktree changes",
                "--no-verify",
            ],
        )?;
    }

    let files: Vec<String> = run_git(
        &lease.repo_root,
        &["diff", "--name-only", &format!("{}..{}", lease.base_commit, lease.branch)],
    )
    .unwrap_or_default()
    .lines()
    .map(str::trim)
    .filter(|l| !l.is_empty())
    .map(str::to_string)
    .collect();

    if files.is_empty() {
        cleanup(&lease.repo_root, &lease.worktree_path, &lease.branch);
        return Ok(MergeReport::NoChanges);
    }

    match run_git(&lease.repo_root, &["merge", "--squash", &lease.branch]) {
        Ok(_) => {
            let _ = std::fs::remove_file(lease.repo_root.join(".git").join("SQUASH_MSG"));
            cleanup(&lease.repo_root, &lease.worktree_path, &lease.branch);
            Ok(MergeReport::Merged { files, branch: lease.branch.clone() })
        }
        Err(detail) => {
            // Restore the main repository cleanly without losing the isolated branch/worktree.
            let _ = run_git(&lease.repo_root, &["reset", "--merge"]);
            let _ = std::fs::remove_file(lease.repo_root.join(".git").join("SQUASH_MSG"));
            Ok(MergeReport::Conflict {
                branch: lease.branch.clone(),
                worktree_path: lease.worktree_path.clone(),
                files,
                detail,
            })
        }
    }
}

/// Removes an isolated worktree and its temporary branch (best-effort).
pub fn cleanup(repo_root: &Path, worktree_path: &Path, branch: &str) {
    let _ = run_git(repo_root, &["worktree", "remove", "--force", &worktree_path.to_string_lossy()]);
    if worktree_path.exists() {
        let _ = std::fs::remove_dir_all(worktree_path);
    }
    let _ = run_git(repo_root, &["worktree", "prune"]);
    if !branch.trim().is_empty() {
        let _ = run_git(repo_root, &["branch", "-D", branch]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn init_temp_repo() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glimpse-wt-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        run_git(&dir, &["init"]).unwrap();
        std::fs::write(dir.join("README.md"), "line 1\nline 2\n").unwrap();
        run_git(&dir, &["add", "-A"]).unwrap();
        run_git(
            &dir,
            &["-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-m", "init"],
        )
        .unwrap();
        dir
    }

    #[test]
    fn parallel_worktrees_merge_cleanly_without_interfering() {
        let repo = init_temp_repo();
        let wt1 = create(&repo, "run11111111").unwrap();
        let wt2 = create(&repo, "run22222222").unwrap();
        assert_ne!(wt1.worktree_path, wt2.worktree_path);

        // Two agents edit disjoint files simultaneously in their own worktrees.
        std::fs::write(wt1.effective_workspace.join("a.txt"), "from agent 1\n").unwrap();
        std::fs::write(wt2.effective_workspace.join("b.txt"), "from agent 2\n").unwrap();
        // Main repo stays untouched while they work.
        assert!(!repo.join("a.txt").exists());
        assert!(!repo.join("b.txt").exists());

        let r1 = merge_back(&wt1).unwrap();
        let r2 = merge_back(&wt2).unwrap();
        assert!(matches!(r1, MergeReport::Merged { ref files, .. } if files == &vec!["a.txt".to_string()]), "{r1:?}");
        assert!(matches!(r2, MergeReport::Merged { ref files, .. } if files == &vec!["b.txt".to_string()]), "{r2:?}");
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap().replace("\r\n", "\n"), "from agent 1\n");
        assert_eq!(std::fs::read_to_string(repo.join("b.txt")).unwrap().replace("\r\n", "\n"), "from agent 2\n");
        assert!(!wt1.worktree_path.exists());
        assert!(!wt2.worktree_path.exists());
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn untouched_worktree_cleans_up_with_no_changes() {
        let repo = init_temp_repo();
        let wt = create(&repo, "noop1234").unwrap();
        let rep = merge_back(&wt).unwrap();
        assert_eq!(rep, MergeReport::NoChanges);
        assert!(!wt.worktree_path.exists());
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn conflicting_worktree_preserves_branch_and_keeps_main_clean() {
        let repo = init_temp_repo();
        let wt1 = create(&repo, "conf1111").unwrap();
        let wt2 = create(&repo, "conf2222").unwrap();

        std::fs::write(wt1.effective_workspace.join("README.md"), "agent 1 edit\nline 2\n").unwrap();
        std::fs::write(wt2.effective_workspace.join("README.md"), "agent 2 edit\nline 2\n").unwrap();

        let r1 = merge_back(&wt1).unwrap();
        assert!(matches!(r1, MergeReport::Merged { .. }));
        // Commit r1 on main so r2 faces a true conflict against main HEAD.
        run_git(
            &repo,
            &["-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-m", "apply r1"],
        )
        .unwrap();

        let r2 = merge_back(&wt2).unwrap();
        assert!(matches!(r2, MergeReport::Conflict { .. }), "{r2:?}");
        // Main repo still has agent 1's clean content, and wt2 is preserved for manual review.
        assert_eq!(std::fs::read_to_string(repo.join("README.md")).unwrap().replace("\r\n", "\n"), "agent 1 edit\nline 2\n");
        assert!(wt2.worktree_path.exists());

        cleanup(&wt2.repo_root, &wt2.worktree_path, &wt2.branch);
        assert!(!wt2.worktree_path.exists());
        let _ = std::fs::remove_dir_all(&repo);
    }
}
