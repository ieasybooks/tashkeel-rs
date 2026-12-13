//! Ctrl-C handling and interruptible waits for blocking workers.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use anyhow::Context;
pub(crate) const EXIT_INTERRUPTED: u8 = 130;

/// Shared Ctrl-C state, read during blocking setup, between chunks and before publication.
#[derive(Clone, Default)]
pub(crate) struct Cancellation(Arc<AtomicBool>);

impl Cancellation {
    pub(crate) fn install() -> anyhow::Result<Self> {
        let cancellation = Self::default();
        let signal = cancellation.clone();
        ctrlc::set_handler(move || {
            if signal.interrupt() {
                // A running native call or blocked output may never reach a checkpoint.
                // The second signal must work without taking locks or waiting for cleanup.
                std::process::exit(i32::from(EXIT_INTERRUPTED));
            }
        })
        .context("installing Ctrl-C handler")?;
        Ok(cancellation)
    }

    pub(crate) fn interrupt(&self) -> bool {
        self.0.swap(true, Ordering::Relaxed)
    }

    pub(crate) fn check(&self) -> tashkeel::Result<()> {
        if self.0.load(Ordering::Relaxed) {
            Err(tashkeel::Error::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Wait for blocking input/setup without making cancellation depend on its return.
    ///
    /// On cancellation the worker is detached until this CLI exits. Output destinations
    /// stay on the main thread and unwind normally; an interrupted model download may
    /// leave its private cache staging directory, never a partially published model.
    pub(crate) fn run_blocking<T: Send + 'static>(
        &self,
        operation: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
    ) -> anyhow::Result<T> {
        self.check()?;
        let (sender, receiver) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("tashkeel-setup".into())
            .spawn(move || {
                let _ = sender.send(operation());
            })
            .context("starting blocking input/setup worker")?;
        loop {
            self.check()?;
            match receiver.recv_timeout(Duration::from_millis(50)) {
                Ok(result) => {
                    self.check()?;
                    return result;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    anyhow::bail!("blocking input/setup worker stopped unexpectedly");
                }
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use super::Cancellation;

    struct Running(Child);

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn wait_for_file(child: &mut Child, file: &Path) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !file.exists() {
            assert!(
                child.try_wait().unwrap().is_none(),
                "signal helper exited early"
            );
            assert!(
                Instant::now() < deadline,
                "signal helper did not reach {}",
                file.display()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn interrupt(child: &Child) {
        assert!(
            Command::new("/bin/kill")
                .args(["-INT", &child.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn second_ctrl_c_exits_even_when_work_never_returns() {
        const CHILD_DIRECTORY: &str = "TASHKEEL_TEST_BLOCKED_INTERRUPT_CHILD";
        if let Some(directory) = std::env::var_os(CHILD_DIRECTORY) {
            let directory = std::path::PathBuf::from(directory);
            let cancellation = Cancellation::install().unwrap();
            fs::write(directory.join("ready"), []).unwrap();
            while cancellation.check().is_ok() {
                std::thread::sleep(Duration::from_millis(10));
            }
            fs::write(directory.join("cancelled"), []).unwrap();
            // Simulate a native call that never returns to a cancellation checkpoint.
            loop {
                std::thread::park();
            }
        }

        let directory = tempfile::tempdir().unwrap();
        let mut process = Running(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "cancellation::tests::second_ctrl_c_exits_even_when_work_never_returns",
                ])
                .env(CHILD_DIRECTORY, directory.path())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        wait_for_file(&mut process.0, &directory.path().join("ready"));
        interrupt(&process.0);
        // Observe the first signal before sending another: Unix can coalesce signals.
        wait_for_file(&mut process.0, &directory.path().join("cancelled"));
        interrupt(&process.0);
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = process.0.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "second Ctrl-C did not force exit"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(status.code(), Some(130));
    }
}
