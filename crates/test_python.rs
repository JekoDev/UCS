// Shared by the compiler's unit, grammar and CLI tests only.
use std::{env, ffi::{OsStr, OsString}, process::Command, sync::OnceLock};

fn accepts(command: &OsStr, expected: Option<&str>) -> bool {
    let Ok(result) = Command::new(command)
        .args(["-I", "-S", "-c", "import sys; print('%d.%d' % sys.version_info[:2])"])
        .output()
    else { return false };
    let Ok(output) = std::str::from_utf8(&result.stdout) else { return false };
    let version = output.trim();
    result.status.success() && version.starts_with("3.") &&
        expected.is_none_or(|required| version == required)
}

pub fn python_command() -> Option<&'static OsStr> {
    static PYTHON: OnceLock<Option<OsString>> = OnceLock::new();
    PYTHON.get_or_init(|| {
        let expected = env::var("UC_TEST_PYTHON_VERSION").ok();
        if let Some(selected) = env::var_os("UC_TEST_PYTHON") {
            assert!(accepts(&selected, expected.as_deref()),
                "UC_TEST_PYTHON must run Python {}: {selected:?}", expected.as_deref().unwrap_or("3"));
            return Some(selected);
        }
        let names = if cfg!(windows) { ["python", "python3"] } else { ["python3", "python"] };
        let found = names.into_iter().map(OsString::from)
            .find(|name| accepts(name, expected.as_deref()));
        if let Some(required) = expected {
            assert!(found.is_some(), "Python {required} required by UC_TEST_PYTHON_VERSION");
        }
        found
    }).as_deref()
}
