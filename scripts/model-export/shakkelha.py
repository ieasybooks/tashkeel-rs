"""Shared artifact checks and Fadel scoring for the Shakkelha tools."""

import hashlib
import importlib.util
from pathlib import Path

MODEL_SHA256 = "41ed03075e80847aaef2bfdb65f123b7f225ff6a179a507b1ec3e6152184fa71"
EVALUATOR_SHA256 = "535b729c349965bfcb6863fc65c06a5465d3b900128ce19ce135998620e32fc8"


def sha256(path):
    with Path(path).open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def score_files(evaluator_path, vocabulary, gold, predictions):
    """Score named files against the caller's exact gold text, including line endings."""
    if sha256(evaluator_path) != EVALUATOR_SHA256:
        raise ValueError("evaluator differs from pinned upstream source")
    spec = importlib.util.spec_from_file_location("fadel_evaluator", evaluator_path)
    evaluator = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(evaluator)

    classes = [vocabulary["classes"][str(i)] for i in range(1, 15)]
    results = {}
    for name, prediction in predictions.items():
        args = (gold, prediction, vocabulary["arabic_letters"], classes, "Fadel")
        scores = []
        for case_ending, no_diacritic in [(True, True), (False, True), (True, False), (False, False)]:
            options = {"case_ending": case_ending, "no_diacritic": no_diacritic}
            scores.append({
                "case_endings": case_ending,
                "include_no_diacritic": no_diacritic,
                "DER_percent": evaluator.calculate_der(*args, **options),
                "WER_percent": evaluator.calculate_wer(*args, **options),
            })
        results[name] = scores
    return results
