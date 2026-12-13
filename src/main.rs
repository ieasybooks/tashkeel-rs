//! `tashkeel`: CPU Arabic diacritization of text and DOCX with explicit model selection.

mod cancellation;
mod cli;
mod command;
mod document;
mod output;
mod setup;

use std::io::{self, IsTerminal, Write};
use std::ops::ControlFlow;
use std::process::ExitCode;

use anyhow::Context;
use tashkeel::Progress;

use crate::cancellation::{Cancellation, EXIT_INTERRUPTED};
use crate::command::{Action, Conversion};
use crate::output::Output;

fn main() -> ExitCode {
    let command = match command::parse() {
        Ok(command) => command,
        Err(code) => return code,
    };
    let result = match command {
        Action::Diacritize(job) => {
            Cancellation::install().and_then(|cancellation| diacritize(job, &cancellation))
        }
        Action::List => command::list_models(),
        Action::Download(args) => {
            Cancellation::install().and_then(|cancellation| setup::download(&args, &cancellation))
        }
        Action::Completions(args) => command::completions(&args),
        Action::Spec => command::spec(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error)
            if matches!(
                error.downcast_ref::<tashkeel::Error>(),
                Some(tashkeel::Error::Cancelled)
            ) =>
        {
            let _ = writeln!(io::stderr().lock(), "interrupted");
            ExitCode::from(EXIT_INTERRUPTED)
        }
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn diacritize(job: Conversion, cancellation: &Cancellation) -> anyhow::Result<()> {
    let document = job.source.read(cancellation);
    cancellation.check()?;
    let document = document?;
    let output = Output::prepare(job.output.as_deref(), job.force)?;
    let mut diacritizer = job.setup.load(job.quiet, cancellation)?;
    let mut progress = ProgressOutput::new(job.quiet);
    let result = document.transform(|text| {
        cancellation.check()?;
        diacritizer.diacritize_with_progress(text, |state| {
            if cancellation.check().is_err() {
                return ControlFlow::Break(());
            }
            progress.update(state);
            ControlFlow::Continue(())
        })
    });
    drop(progress);
    cancellation.check()?;
    output.write(&result.context("diacritizing input")?, cancellation)
}

struct ProgressOutput {
    visible: bool,
    started: bool,
}

impl ProgressOutput {
    fn new(quiet: bool) -> Self {
        Self {
            visible: !quiet && io::stderr().is_terminal(),
            started: false,
        }
    }

    fn update(&mut self, progress: Progress) {
        if self.visible {
            self.started = true;
            let _ = write!(
                io::stderr().lock(),
                "\rChunks: {}/{}   ",
                progress.completed,
                progress.total
            );
            let _ = io::stderr().flush();
        }
    }
}

impl Drop for ProgressOutput {
    fn drop(&mut self) {
        if self.started {
            let _ = writeln!(io::stderr().lock());
        }
    }
}
