// Test double for the Python executable in the isolated Windows preview app.
// Validate the command shape, signal that the child is running, then wait.
// Never interpret the arguments as a program or execute generated code.
use std::{env, fs, io::Write, path::PathBuf, process, thread, time::Duration};

fn main() {
    let root = PathBuf::from(env::var_os("UC_PREVIEW_FIXTURE").unwrap());
    assert!(root.file_name().unwrap().to_string_lossy().starts_with("preview-test-"));
    let args: Vec<_> = env::args().skip(1).collect();
    assert_eq!(&args[..3], ["-I", "-S", "-c"]);
    let (stage, staged) = match args.len() {
        4 if args[3].contains("sys.version") => ("versionExit", String::new()),
        5 if args[3].contains("compile(") => {
            let path = PathBuf::from(&args[4]);
            let parent = path.parent().unwrap();
            assert!(parent.file_name().unwrap().to_string_lossy().starts_with("uc-validation-"));
            assert!(fs::read_to_string(&path).unwrap().contains("Hello from UC xD queued"));
            ("validationExit", path.display().to_string())
        }
        _ => panic!("unexpected checker invocation"),
    };
    let marker = root.join(format!("{stage}.uc"));
    let mut file = fs::File::create_new(marker).unwrap();
    writeln!(file, "// {}\n// {staged}", process::id()).unwrap();
    drop(file);
    thread::sleep(Duration::from_secs(20));
    process::exit(1);
}
