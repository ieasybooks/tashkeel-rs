"""Model maintenance commands must reject conflicting paths before doing work."""

import contextlib
import io
import os
from pathlib import Path
import runpy
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch


class ModelExport(unittest.TestCase):
    def setUp(self):
        parent = Path("target/validation")
        parent.mkdir(parents=True, exist_ok=True)
        directory = tempfile.TemporaryDirectory(dir=parent)
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.source = self.directory / "source"
        self.source.write_bytes(b"original data")

    def reject(self, command, **paths):
        scripts = Path("scripts/model-export").resolve()
        argv = [str(scripts / f"{command}.py")]
        for name, path in paths.items():
            argv.extend(["--" + name.replace("_", "-"), str(path)])
        # Argument checking runs before any model reads. Keep CI independent
        # of the optional conversion environment and the large model files.
        modules = {name: MagicMock() for name in ("numpy", "onnx", "onnxruntime", "h5py")}
        errors = io.StringIO()
        with (patch.dict(sys.modules, modules), patch.object(sys, "argv", argv),
              patch.object(sys, "path", [str(scripts), *sys.path]), contextlib.redirect_stderr(errors)):
            with self.assertRaises(SystemExit) as exit_status:
                runpy.run_path(argv[0], run_name="__main__")
        self.assertEqual(exit_status.exception.code, 2)
        self.assertIn("output paths", errors.getvalue())
        self.assertEqual(self.source.read_bytes(), b"original data")

    def test_export_report_cannot_replace_checkpoint_or_model(self):
        model = self.directory / "model.onnx"
        for report in (self.source, model):
            with self.subTest(report=report):
                self.reject("export_shakkelha", checkpoint=self.source, output=model, report=report)
                self.assertFalse(model.exists())

    def test_validation_report_cannot_replace_corpus_or_predictions(self):
        predictions = self.directory / "predictions"
        for report in (self.source, predictions):
            with self.subTest(report=report):
                self.reject("validate_shakkelha", model="model", checkpoint="checkpoint",
                            published="published", gold=self.source, report=report, output=predictions)
                self.assertFalse(predictions.exists())

    def test_cli_validation_protects_hard_linked_corpus(self):
        try:
            os.link(self.source, self.directory / "input.txt")
        except OSError as error:
            self.skipTest(f"hard links unavailable: {error}")
        self.reject("validate_cli", binary="cli", model_dir="models", ort_library="runtime",
                    evaluator="evaluate.py", gold=self.source, report="report", output_dir=self.directory)
