//! Run the source checkout's offline Python regressions when Python is installed.

use std::path::Path;
use std::process::Command;

#[test]
fn maintenance_scripts() {
    if !Path::new(".github/scripts/onnxruntime.py").is_file() {
        return;
    }
    let candidates = if cfg!(windows) {
        ["python", "python3"]
    } else {
        ["python3", "python"]
    };
    for python in candidates {
        match Command::new(python)
            .args(["-I", "-B", "-m", "unittest", "discover", "-s", "tests"])
            .output()
        {
            Ok(output) => {
                assert!(
                    output.status.success(),
                    "{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                return;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => panic!("running {python}: {error}"),
        }
    }
    eprintln!("Python unavailable, skipping the maintenance script checks");
}
