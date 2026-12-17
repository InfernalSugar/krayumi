//! The gallery's files (S18-T29): every project in the projects folder (Settings › Files)
//! and its subfolders, read off the window's thread, and what can be done to several at
//! once: duplicate, move to a folder, export as pictures, move to the bin. A new folder.
//! The gallery's own order is kept in Settings, by folder (`gallery_order`).
//!
//! Nothing here deletes a file outright: "Delete" moves it to the system's bin (Linux: the
//! freedesktop Trash, where the file manager can put it back).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::engine::files::listing::{self, Listed};

/// The project files the gallery lists.
pub const EXTS: [&str; 3] = ["krayumi", "ppstudio", "krsketch"];

/// How the gallery is sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    Name,
    /// newest first
    #[default]
    Date,
    /// the order they were dragged to
    Own,
}

impl Sort {
    pub fn key(self) -> &'static str {
        match self {
            Sort::Name => "name",
            Sort::Date => "date",
            Sort::Own => "own",
        }
    }
    pub fn of(k: &str) -> Sort {
        match k {
            "name" => Sort::Name,
            "own" => Sort::Own,
            _ => Sort::Date,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Sort::Name => "Name",
            Sort::Date => "Date",
            Sort::Own => "Your order",
        }
    }
    /// The next one (the sort pill steps through them).
    pub fn next(self) -> Sort {
        match self {
            Sort::Date => Sort::Name,
            Sort::Name => Sort::Own,
            Sort::Own => Sort::Date,
        }
    }
}

/// A folder in the gallery: its name, how many projects are in it, its newest one's
/// picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub path: PathBuf,
    pub name: String,
    pub projects: usize,
    pub modified: Option<SystemTime>,
    pub cover: Option<listing::Thumb>,
}

/// What a folder of the gallery holds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listing {
    pub dir: PathBuf,
    pub folders: Vec<Folder>,
    pub projects: Vec<Listed>,
}

/// Whether `p` is a project the gallery lists.
pub fn is_project(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn hidden(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_none_or(|n| n.starts_with('.'))
}

/// The projects and folders straight in `dir` (hidden ones left out), unsorted.
pub fn scan(dir: &Path) -> Listing {
    let mut out = Listing {
        dir: dir.to_path_buf(),
        ..Default::default()
    };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if hidden(&p) {
            continue;
        }
        if p.is_dir() {
            // (its projects: the newest one's picture on the folder)
            let mut inside: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(&p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|q| is_project(q) && !hidden(q))
                .map(|q| {
                    let t = std::fs::metadata(&q)
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH);
                    (t, q)
                })
                .collect();
            inside.sort_by_key(|x| std::cmp::Reverse(x.0));
            let cover = inside
                .first()
                .and_then(|(_, q)| listing::peek(q, String::new()).thumb);
            out.folders.push(Folder {
                name: p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                projects: inside.len(),
                modified: inside.first().map(|x| x.0),
                cover,
                path: p,
            });
        } else if is_project(&p) {
            out.projects.push(listing::peek(&p, listing::stem(&p)));
        }
    }
    out
}

/// The file's name the gallery's own order keeps.
fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Sorts the listing: by name, newest first, or in `own` order (file names; ones not in
/// it after, newest first). Folders come first, by name (newest first for Date).
pub fn sort(l: &mut Listing, by: Sort, own: &[String]) {
    let lower = |s: &str| s.to_lowercase();
    match by {
        Sort::Date => {
            l.folders.sort_by_key(|f| std::cmp::Reverse(f.modified));
        }
        _ => l.folders.sort_by_key(|f| lower(&f.name)),
    }
    match by {
        Sort::Name => l.projects.sort_by_key(|p| lower(&p.name)),
        Sort::Date => l.projects.sort_by_key(|p| std::cmp::Reverse(p.modified)),
        Sort::Own => l.projects.sort_by(|a, b| {
            let at = |p: &Listed| own.iter().position(|n| *n == file_name(&p.path));
            match (at(a), at(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => b.modified.cmp(&a.modified),
            }
        }),
    }
}

/// The own order after dragging `moved` to just before `before` (none: to the end), as file
/// names, from the order shown.
pub fn reorder(shown: &[PathBuf], moved: &Path, before: Option<&Path>) -> Vec<String> {
    let mut v: Vec<PathBuf> = shown.iter().filter(|p| *p != moved).cloned().collect();
    let at = before
        .and_then(|b| v.iter().position(|p| p == b))
        .unwrap_or(v.len());
    v.insert(at, moved.to_path_buf());
    v.iter().map(|p| file_name(p)).collect()
}

/// A free name in `dir` for `stem` + `ext` (" 2", " 3"… added when it's taken).
pub fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let with = |s: &str| {
        if ext.is_empty() {
            dir.join(s)
        } else {
            dir.join(format!("{s}.{ext}"))
        }
    };
    let first = with(stem);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| with(&format!("{stem} {n}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

fn ext(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A copy beside it: "Fox copy.ppstudio" (then "Fox copy 2"…).
pub fn duplicate(p: &Path) -> std::io::Result<PathBuf> {
    let dir = p.parent().unwrap_or(Path::new("."));
    let to = free_name(dir, &format!("{} copy", listing::stem(p)), &ext(p));
    std::fs::copy(p, &to)?;
    Ok(to)
}

/// Moves it into `dir` (a free name there if its own is taken; across drives: copied, then
/// the original removed).
pub fn move_into(p: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    if p.parent() == Some(dir) {
        return Ok(p.to_path_buf());
    }
    let to = free_name(dir, &listing::stem(p), &ext(p));
    if std::fs::rename(p, &to).is_err() {
        std::fs::copy(p, &to)?;
        std::fs::remove_file(p)?;
    }
    Ok(to)
}

/// A new folder in `dir` ("New folder", then "New folder 2"…, or the name given).
pub fn new_folder(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let name = name.trim().replace(['/', '\\'], "-");
    let name = if name.is_empty() || name.starts_with('.') {
        "New folder".to_string()
    } else {
        name
    };
    let p = free_name(dir, &name, "");
    std::fs::create_dir_all(&p)?;
    Ok(p)
}

/// The bin's folder (Linux: the freedesktop Trash in the data folder; elsewhere: one of
/// Krayumi's own in its state folder).
#[cfg_attr(windows, allow(dead_code))]
fn bin() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        // (tests: a bin of their own, never the person's)
        #[cfg(test)]
        let data = crate::paths::state_dir().join("data");
        #[cfg(not(test))]
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            });
        data.join("Trash")
    }
    #[cfg(not(target_os = "linux"))]
    {
        crate::paths::state_dir().join("bin")
    }
}

/// Moves it to the system's bin, where the file manager can put it back. Windows: the
/// Recycle Bin (returns the path it had: the bin keeps it under a name of its own).
#[cfg(windows)]
pub fn to_bin(p: &Path) -> std::io::Result<PathBuf> {
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };
    // (FOF_WANTNUKEWARNING: where there's no Recycle Bin, such as a network share, Windows
    // asks before deleting for good instead of doing it quietly)
    const FOF_WANTNUKEWARNING: u32 = 0x4000;
    if !p.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "not there",
        ));
    }
    // (a whole path: a relative one isn't recycled; the shell doesn't take \\?\ paths;
    // the list ends in two NULs)
    let abs = std::path::absolute(p)?;
    let mut wide: Vec<u16> = abs.as_os_str().to_string_lossy().encode_utf16().collect();
    wide.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: wide.as_ptr(),
        fFlags: (FOF_ALLOWUNDO
            | FOF_NOCONFIRMATION
            | FOF_SILENT
            | FOF_NOERRORUI
            | FOF_WANTNUKEWARNING) as u16,
        ..Default::default()
    };
    // SAFETY: a filled-in operation, its list NUL-ended twice, alive for the call
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted != 0 || p.exists() {
        return Err(std::io::Error::other(format!(
            "the Recycle Bin didn't take it (error {r:#x})"
        )));
    }
    Ok(abs)
}

/// Moves it to the bin, where the file manager can put it back (its `.trashinfo` says
/// where it came from and when).
#[cfg(not(windows))]
pub fn to_bin(p: &Path) -> std::io::Result<PathBuf> {
    let bin = bin();
    let files = bin.join("files");
    let info = bin.join("info");
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let to = free_name(&files, &listing::stem(p), &ext(p));
    let name = file_name(&to);
    let abs = std::fs::canonicalize(p)?;
    let when = trash_time(SystemTime::now());
    std::fs::write(
        info.join(format!("{name}.trashinfo")),
        format!(
            "[Trash Info]\nPath={}\nDeletionDate={when}\n",
            escape_path(&abs)
        ),
    )?;
    if std::fs::rename(p, &to).is_err() {
        std::fs::copy(p, &to)?;
        std::fs::remove_file(p)?;
    }
    Ok(to)
}

/// A path as a `.trashinfo` keeps it (bytes outside the plain ones percent-escaped).
#[cfg_attr(windows, allow(dead_code))]
fn escape_path(p: &Path) -> String {
    let mut s = String::new();
    for b in p.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// "2026-12-07T18:32:14" (UTC: the format the Trash spec asks for).
#[cfg_attr(windows, allow(dead_code))]
fn trash_time(t: SystemTime) -> String {
    let secs = t
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // (days since 1970 to a date: Howard Hinnant's civil_from_days)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// Every folder a project can be moved to: the projects folder and the folders in it,
/// three deep, as (path, name shown).
pub fn folders_under(root: &Path) -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, label: &str, depth: usize, out: &mut Vec<(PathBuf, String)>) {
        if depth > 3 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut subs: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && !hidden(p))
            .collect();
        subs.sort_by_key(|p| file_name(p).to_lowercase());
        for p in subs {
            let l = format!("{label} › {}", file_name(&p));
            out.push((p.clone(), l.clone()));
            walk(&p, &l, depth + 1, out);
        }
    }
    let mut out = vec![(root.to_path_buf(), "Projects".to_string())];
    walk(root, "Projects", 1, &mut out);
    out
}

/// What several projects were done to, said once it's done.
pub fn said(what: &str, n: usize, failed: usize) -> String {
    let things = if n == 1 { "project" } else { "projects" };
    let mut s = format!("{what} {n} {things}.");
    if failed > 0 {
        s.push_str(&format!(
            " {failed} couldn't be: check the folder can be written to."
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("krayumi-gallery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_folder_lists_its_projects_and_subfolders_not_other_files() {
        let d = folder("scan");
        std::fs::write(d.join("Fox.ppstudio"), b"x").unwrap();
        std::fs::write(d.join("Sketches.krsketch"), b"x").unwrap();
        std::fs::write(d.join("notes.txt"), b"x").unwrap();
        std::fs::write(d.join(".hidden.ppstudio"), b"x").unwrap();
        std::fs::create_dir_all(d.join("Characters")).unwrap();
        std::fs::write(d.join("Characters/Ann.ppstudio"), b"x").unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        let l = scan(&d);
        let mut names: Vec<&str> = l.projects.iter().map(|p| p.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Fox", "Sketches"]);
        assert_eq!(l.folders.len(), 1);
        assert_eq!(l.folders[0].name, "Characters");
        assert_eq!(l.folders[0].projects, 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sorting_by_name_date_and_own_order() {
        let at = |s: u64| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s));
        let item = |n: &str, t| Listed {
            path: PathBuf::from(format!("/p/{n}.ppstudio")),
            of: None,
            name: n.into(),
            size: None,
            layers: 0,
            bytes: 0,
            modified: at(t),
            thumb: None,
            found: true,
            stale: false,
        };
        let mut l = Listing {
            projects: vec![item("b", 1), item("A", 3), item("c", 2)],
            ..Default::default()
        };
        let names = |l: &Listing| {
            l.projects
                .iter()
                .map(|p| p.name.clone())
                .collect::<Vec<_>>()
        };
        sort(&mut l, Sort::Name, &[]);
        assert_eq!(names(&l), ["A", "b", "c"]);
        sort(&mut l, Sort::Date, &[]);
        assert_eq!(names(&l), ["A", "c", "b"]);
        sort(
            &mut l,
            Sort::Own,
            &["c.ppstudio".into(), "b.ppstudio".into()],
        );
        assert_eq!(
            names(&l),
            ["c", "b", "A"],
            "own order, then the rest newest first"
        );
        // dragging A before c
        let shown: Vec<PathBuf> = l.projects.iter().map(|p| p.path.clone()).collect();
        assert_eq!(
            reorder(&shown, &shown[2], Some(&shown[0])),
            ["A.ppstudio", "c.ppstudio", "b.ppstudio"]
        );
        assert_eq!(
            reorder(&shown, &shown[0], None),
            ["b.ppstudio", "A.ppstudio", "c.ppstudio"],
            "to the end"
        );
    }

    /// How many items the Recycle Bin of `p`'s drive holds.
    #[cfg(windows)]
    fn recycled(p: &Path) -> i64 {
        use windows_sys::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
        let abs = std::path::absolute(p).unwrap();
        let root: Vec<u16> = format!("{}\\", &abs.to_string_lossy()[..2])
            .encode_utf16()
            .chain([0])
            .collect();
        let mut q = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            i64Size: 0,
            i64NumItems: 0,
        };
        // SAFETY: a NUL-ended root path, a sized answer
        let hr = unsafe { SHQueryRecycleBinW(root.as_ptr(), &mut q) };
        assert!(hr >= 0, "SHQueryRecycleBinW {hr:#x}");
        q.i64NumItems
    }

    #[test]
    fn duplicate_move_new_folder_and_bin_keep_every_file() {
        let d = folder("ops");
        let p = d.join("Fox.ppstudio");
        std::fs::write(&p, b"fox").unwrap();
        let c = duplicate(&p).unwrap();
        assert_eq!(c, d.join("Fox copy.ppstudio"));
        assert_eq!(duplicate(&p).unwrap(), d.join("Fox copy 2.ppstudio"));
        let sub = new_folder(&d, "").unwrap();
        assert_eq!(sub, d.join("New folder"));
        assert_eq!(new_folder(&d, "").unwrap(), d.join("New folder 2"));
        assert_eq!(new_folder(&d, "a/b").unwrap(), d.join("a-b"));
        let moved = move_into(&c, &sub).unwrap();
        assert_eq!(moved, sub.join("Fox copy.ppstudio"));
        assert!(!c.exists() && moved.exists());
        // a name taken there: another
        std::fs::write(d.join("Fox copy.ppstudio"), b"y").unwrap();
        assert_eq!(
            move_into(&d.join("Fox copy.ppstudio"), &sub).unwrap(),
            sub.join("Fox copy 2.ppstudio")
        );
        // the bin: gone from here, there with where it came from
        #[cfg(not(windows))]
        {
            let binned = to_bin(&p).unwrap();
            assert!(!p.exists());
            assert_eq!(std::fs::read(&binned).unwrap(), b"fox");
            let info = binned
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("info")
                .join(format!("{}.trashinfo", file_name(&binned)));
            let text = std::fs::read_to_string(info).unwrap();
            assert!(text.starts_with("[Trash Info]\nPath=/"), "{text}");
            assert!(text.contains("Fox.ppstudio"));
            assert!(text.contains("DeletionDate=20"));
        }
        // Windows: the Recycle Bin holds one more (#999)
        #[cfg(windows)]
        {
            let before = recycled(&p);
            to_bin(&p).unwrap();
            assert!(!p.exists());
            assert_eq!(recycled(&p), before + 1, "in the Recycle Bin");
            assert!(to_bin(&p).is_err(), "nothing left to bin");
        }
        let all = folders_under(&d);
        assert_eq!(all[0].1, "Projects");
        assert!(all.iter().any(|(_, l)| l == "Projects › New folder"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_bins_dates_are_utc_calendar_dates() {
        let t = |s: u64| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s);
        assert_eq!(trash_time(t(0)), "1970-01-01T00:00:00");
        assert_eq!(trash_time(t(1_796_667_840)), "2026-12-07T18:24:00");
        assert_eq!(trash_time(t(951_782_400)), "2000-02-29T00:00:00");
    }
}
