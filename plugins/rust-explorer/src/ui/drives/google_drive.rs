//! Drive for desktop reports the cache disk's capacity to Windows. Use the account quota
//! for display only when exactly one streamed volume and one enabled account can be matched.
mod database;
mod quota;
use std::{cell::RefCell, path::PathBuf, thread, time::{Duration, Instant}};

type Space = (u64, u64); // free, total

#[derive(Default)]
struct Cache {
    letter: Option<char>,
    space: Option<Space>,
    checked: Option<Instant>,
    task: Option<thread::JoinHandle<Option<Space>>>,
}

thread_local! { static CACHE: RefCell<Cache> = RefCell::new(Cache::default()); }

pub(super) fn select(letters: &[char]) {
    let letter = match letters { [one] => Some(*one), _ => None };
    CACHE.with_borrow_mut(|c| {
        if c.letter != letter { *c = Cache { letter, ..Cache::default() }; }
    });
    poll();
}

pub(super) fn cached(root: &str) -> Option<Space> {
    CACHE.with_borrow(|c| c.space.filter(|_| c.letter == root.chars().next()))
}

/// Called by the existing disk refresh timer. Never wait on DriveFS or on a busy database in the UI.
pub(super) fn poll() {
    CACHE.with_borrow_mut(|c| {
        let Some(letter) = c.letter else { return; };
        if let Some(task) = &c.task {
            if !task.is_finished() { return; }
            c.space = c.task.take().and_then(|t| t.join().ok().flatten());
        }
        if c.checked.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) { return; }
        c.checked = Some(Instant::now());
        c.task = thread::Builder::new().name("drive-quota".into()).spawn(move || read(letter)).ok();
        if c.task.is_none() { c.space = None; }
    });
}

fn read(letter: char) -> Option<Space> {
    if winrust_common::proc::elevated() { return None; }
    let key = format!(r"HKCU\Software\Classes\Applications\Explorer.exe\Drives\{letter}\DefaultIcon");
    let icon = winrust_common::reg::get_text(&key, "")?;
    if !icon.to_ascii_lowercase().ends_with(r"\googledrivefs.exe") { return None; }
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Google\DriveFS");
    let mut account = None;
    for entry in std::fs::read_dir(base).ok()? {
        let entry = entry.ok()?;
        if !entry.file_name().as_encoded_bytes().iter().all(u8::is_ascii_digit) { continue; }
        let path = entry.path();
        if !path.join("enabled").try_exists().ok()? { continue; }
        if account.is_some() { return None; }
        account = Some(path);
    }
    database::read(&account?.join("metadata_sqlite_db"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quota_never_follows_another_drive_or_an_ambiguous_mount() {
        let quota = Some((3 << 40, 6 << 40));
        CACHE.with_borrow_mut(|c| *c = Cache {
            letter: Some('X'), space: quota, checked: Some(Instant::now()), task: None,
        });
        select(&['X']);
        assert_eq!(cached(r"X:\"), quota);
        assert_eq!(cached(r"C:\"), None);
        select(&['X', 'Y']);
        assert_eq!(cached(r"X:\"), None);
        assert_eq!(cached(r"Y:\"), None);
    }
}
