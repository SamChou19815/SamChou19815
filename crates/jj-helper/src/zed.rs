//! Open revision or per-file diffs in Zed's native diff viewer via `zed --diff`.
//!
//! Zed's `--diff` compares paths on disk, so the two sides are materialized
//! into a temp directory kept after `zed` exits (Zed reads buffers and directory
//! diffs asynchronously). Temp dirs from earlier sessions are cleaned up once
//! they are over an hour old.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};

use crate::jj::Jj;

type FileSides = (PathBuf, Option<Vec<u8>>, Option<Vec<u8>>);

#[derive(Clone, Debug)]
pub struct DiffSpec {
    pub rev: String,
    pub path: Option<String>,
}

pub fn open_diff(jj: &Jj, spec: &DiffSpec) -> Result<usize> {
    let program = match std::env::var("JJ_HELPER_ZED") {
        Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => PathBuf::from("zed"),
    };
    open_diff_with(jj, spec, &program)
}

fn open_diff_with(jj: &Jj, spec: &DiffSpec, program: &Path) -> Result<usize> {
    let to_id = jj
        .commit_ids(&spec.rev)?
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("{} resolved to nothing", spec.rev))?;
    let base_rev = match jj.first_parent_id(&to_id)? {
        Some(p) => p,
        None => "root()".to_string(),
    };
    let workspace = jj.workspace_root()?;

    let paths: Vec<String> = match &spec.path {
        Some(p) => vec![p.clone()],
        None => {
            let out = jj
                .command()
                .current_dir(&workspace)
                .args([
                    "diff",
                    "--ignore-working-copy",
                    "--summary",
                    "--from",
                    &base_rev,
                    "--to",
                    &to_id,
                ])
                .stdin(Stdio::null())
                .output()
                .context("failed to run jj diff --summary")?;
            if !out.status.success() {
                bail!(
                    "jj diff --summary failed:\n{}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            let summary = String::from_utf8_lossy(&out.stdout);
            summary
                .lines()
                .filter_map(|l| l.split_once(' ').map(|(_, p)| p.to_string()))
                .filter(|p| !p.is_empty())
                .collect()
        }
    };
    if paths.is_empty() {
        bail!("no files in this change");
    }

    let workspace: &Path = &workspace;
    let pairs: Vec<FileSides> = std::thread::scope(|s| -> Result<_> {
        let mut out = Vec::new();
        for chunk in paths.chunks(16) {
            let handles: Vec<_> = chunk
                .iter()
                .map(|raw| {
                    let rel = safe_rel_path(raw);
                    let base_rev = &base_rev;
                    let to_id = &to_id;
                    s.spawn(move || -> Result<_> {
                        let Some(rel) = rel else { return Ok(None) };
                        let old = jj.file_bytes(base_rev, workspace, &rel)?;
                        let new = jj.file_bytes(to_id, workspace, &rel)?;
                        Ok(Some((rel, old, new)))
                    })
                })
                .collect();
            for h in handles {
                if let Some(item) = h.join().expect("zed diff thread panicked")? {
                    out.push(item);
                }
            }
        }
        Ok(out)
    })?;

    cleanup_old_temp_dirs();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("jj-helper-zed-{}-{stamp}", std::process::id()));
    let old_root = root.join("old");
    let new_root = root.join("new");
    fs::create_dir_all(&old_root)?;
    fs::create_dir_all(&new_root)?;

    let (count, diff_args): (usize, Vec<PathBuf>) = if spec.path.is_some() {
        let Some((rel, old, new)) = pairs.into_iter().next() else {
            let _ = fs::remove_dir_all(&root);
            bail!("nothing to diff");
        };
        if old.is_none() && new.is_none() {
            let _ = fs::remove_dir_all(&root);
            bail!("{} not found in {}", rel.display(), spec.rev);
        }
        let old_file = old_root.join(&rel);
        let new_file = new_root.join(&rel);
        write_side(&old_file, Some(old.unwrap_or_default()))?;
        write_side(&new_file, Some(new.unwrap_or_default()))?;
        (1, vec![old_file, new_file])
    } else {
        let count = pairs.len();
        for (rel, old, new) in pairs {
            write_side(&old_root.join(&rel), old)?;
            write_side(&new_root.join(&rel), new)?;
        }
        (count, vec![old_root, new_root])
    };

    if let Err(e) = run_zed(program, &diff_args) {
        let _ = fs::remove_dir_all(&root);
        return Err(e);
    }
    Ok(count)
}

fn write_side(path: &Path, contents: Option<Vec<u8>>) -> Result<()> {
    if let Some(bytes) = contents {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)?;
    }
    Ok(())
}

fn safe_rel_path(raw: &str) -> Option<PathBuf> {
    let rel = Path::new(raw);
    if rel
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let path: PathBuf = rel.components().collect();
    (!path.as_os_str().is_empty()).then_some(path)
}

fn cleanup_old_temp_dirs() {
    let Ok(entries) = fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with("jj-helper-zed-")
        {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > Duration::from_secs(60 * 60));
        if old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn run_zed(program: &Path, args: &[PathBuf]) -> Result<()> {
    let run = |prog: &Path| {
        Command::new(prog)
            .arg("--diff")
            .args(args)
            .stdin(Stdio::null())
            .output()
    };
    let out = match run(program) {
        Ok(out) => out,
        Err(e) if e.kind() == io::ErrorKind::NotFound && program == Path::new("zed") => {
            let mac_cli = Path::new("/Applications/Zed.app/Contents/MacOS/cli");
            if mac_cli.is_file() {
                run(mac_cli)?
            } else {
                return Err(e).context("failed to run zed (is Zed's CLI installed and on PATH?)");
            }
        }
        Err(e) => return Err(e).context("failed to run zed (is Zed's CLI installed and on PATH?)"),
    };
    if !out.status.success() {
        bail!(
            "zed --diff failed:\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rel_paths_never_escape_temp_dir() {
        assert_eq!(
            safe_rel_path("crates/a/./b.rs"),
            Some(PathBuf::from("crates/a/b.rs"))
        );
        assert_eq!(safe_rel_path("../outside/file.rs"), None);
        assert_eq!(safe_rel_path("/abs/file.rs"), None);
        assert_eq!(safe_rel_path(""), None);
        assert_eq!(safe_rel_path("/"), None);
    }

    #[test]
    #[cfg(unix)]
    fn run_zed_passes_diff_pairs_and_reports_failure() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "jj-helper-zed-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("fake-zed");
        let log = dir.join("args.txt");
        fs::write(
            &script,
            format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\n", log.display()),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        run_zed(&script, &[a.clone(), b.clone()]).unwrap();
        let logged = fs::read_to_string(&log).unwrap();
        assert_eq!(
            logged.lines().collect::<Vec<_>>(),
            vec!["--diff", a.to_str().unwrap(), b.to_str().unwrap()]
        );

        fs::write(&script, "#!/bin/sh\necho boom >&2\nexit 1\n").unwrap();
        let err = run_zed(&script, &[a, b]).unwrap_err().to_string();
        assert!(err.contains("boom"), "{err}");

        let missing = dir.join("missing-zed");
        assert!(run_zed(&missing, &[]).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
