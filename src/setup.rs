//! Local model verification, explicit downloads and runtime-path checks.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use tashkeel::{Diacritizer, InferenceOptions, Model, models};

use crate::cancellation::Cancellation;
use crate::cli::Download;

pub(crate) struct ModelSetup {
    pub model: Model,
    pub model_dir: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub offline: bool,
    pub options: InferenceOptions,
}

fn cache_directory(explicit: Option<&Path>) -> anyhow::Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path.to_owned());
    }
    dirs::cache_dir()
        .map(|path| path.join("tashkeel"))
        .context("cannot locate the user cache directory; pass --cache-dir DIR")
}

impl ModelSetup {
    pub(crate) fn load(
        self,
        quiet: bool,
        cancellation: &Cancellation,
    ) -> anyhow::Result<Diacritizer> {
        check_runtime_path(self.options.runtime_path.as_deref())?;
        let directory = self.model_directory(quiet, cancellation);
        cancellation.check()?;
        let directory = directory?;
        cancellation.run_blocking(move || {
            Diacritizer::load(self.model, &directory, self.options).context("loading the selected model; install CPU ONNX Runtime and pass --ort-library PATH (see the README for setup instructions)")
        })
    }

    fn model_directory(&self, quiet: bool, cancellation: &Cancellation) -> anyhow::Result<PathBuf> {
        let model = self.model;
        let directory = if let Some(directory) = &self.model_dir {
            directory.clone()
        } else {
            let cache = cache_directory(self.cache_dir.as_deref())?;
            if !self.offline {
                return prepare_cache(model, cache, quiet, cancellation).with_context(|| {
                    format!("preparing {model} model; check network access or supply verified files with --model-dir DIR")
                });
            }
            models::model_dir(model, &cache)
        };
        let explicit = self.model_dir.is_some();
        cancellation.run_blocking(move || {
            models::verify(model, &directory).with_context(|| {
                if explicit {
                    format!("verifying --model-dir {} for {model}; supply the pinned files for this model (no downloads are attempted with --model-dir)", directory.display())
                } else {
                    format!("offline: {model} model files are missing or invalid in {}; run `tashkeel models download --model {model}` with this --cache-dir while online, or pass --model-dir DIR", directory.display())
                }
            })?;
            Ok(directory)
        })
    }
}

fn prepare_cache(
    model: Model,
    cache: PathBuf,
    quiet: bool,
    cancellation: &Cancellation,
) -> anyhow::Result<PathBuf> {
    if !quiet {
        let _ = writeln!(
            io::stderr().lock(),
            "Preparing verified {model} model files in {}",
            cache.display()
        );
    }
    cancellation.run_blocking(move || Ok(models::ensure(model, &cache)?))
}

/// Reject a missing explicit library before any model download.
fn check_runtime_path(path: Option<&Path>) -> anyhow::Result<()> {
    if let Some(path) = path {
        let metadata = fs::metadata(path).with_context(|| {
            format!("reading ONNX Runtime library {}; install CPU ONNX Runtime and pass --ort-library PATH (see the README for setup instructions)", path.display())
        })?;
        ensure!(
            metadata.is_file(),
            "ONNX Runtime library {} is not a regular file; pass --ort-library PATH to the shared library",
            path.display()
        );
    }
    Ok(())
}

/// Download weights without initializing the native runtime, then print their directory.
pub(crate) fn download(args: &Download, cancellation: &Cancellation) -> anyhow::Result<()> {
    let cache = cache_directory(args.cache_dir.as_deref())?;
    let directory = prepare_cache(args.model, cache, args.quiet, cancellation)
        .with_context(|| format!("downloading and verifying {}", args.model))?;
    writeln!(io::stdout().lock(), "{}", directory.display())?;
    Ok(())
}
