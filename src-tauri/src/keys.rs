//! Process keys: `"<project path>:<script name>"`.
//!
//! Scripts are routinely called `dev:web` or `build:prod`, so a key has to be
//! split at the *first* colon after the path. Splitting at the last one, which
//! is what every caller used to do on its own, turned `D:\app:dev:web` into a
//! project called `D:\app:dev` that nobody has ever scanned.

/// Build the key for one script of one project.
pub fn join(path: &str, script: &str) -> String {
    format!("{path}:{script}")
}

/// Split a key into its project path and script name.
///
/// A key with no script comes back whole with an empty script.
pub fn split(key: &str) -> (&str, &str) {
    let bytes = key.as_bytes();
    // Windows extended paths start with \\?\ before the drive letter.
    let base = if key.starts_with(r"\\?\") { 4 } else { 0 };
    let drive = bytes.len() > base + 1
        && bytes[base].is_ascii_alphabetic()
        && bytes[base + 1] == b':';
    let from = if drive { base + 2 } else { base };

    match key[from..].find(':') {
        Some(i) => (&key[..from + i], &key[from + i + 1..]),
        None => (key, ""),
    }
}

/// The project a key belongs to.
pub fn path_of(key: &str) -> &str {
    split(key).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_a_windows_key() {
        assert_eq!(split(r"D:\proj:dev"), (r"D:\proj", "dev"));
        assert_eq!(split("D:/proj:dev"), ("D:/proj", "dev"));
    }

    #[test]
    fn a_script_name_may_contain_colons() {
        assert_eq!(split(r"D:\proj:dev:web"), (r"D:\proj", "dev:web"));
        assert_eq!(split("/home/me/proj:build:prod:eu"), ("/home/me/proj", "build:prod:eu"));
        assert_eq!(split(r"D:\proj:$ npm run dev:api"), (r"D:\proj", "$ npm run dev:api"));
    }

    #[test]
    fn a_path_without_a_script_is_left_whole() {
        assert_eq!(split(r"D:\proj"), (r"D:\proj", ""));
        assert_eq!(split("/home/me/proj"), ("/home/me/proj", ""));
        assert_eq!(split(r"\\?\C:\proj:dev"), (r"\\?\C:\proj", "dev"));
    }

    #[test]
    fn joining_and_splitting_agree() {
        let key = join(r"C:\a b\c", "dev:x");
        assert_eq!(split(&key), (r"C:\a b\c", "dev:x"));
    }
}
