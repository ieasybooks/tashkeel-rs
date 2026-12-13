#!/usr/bin/env python3
"""Provision checksum-pinned CPU ONNX Runtime for CI and release bundles.

Python is build/setup tooling only; the Rust executable loads the native library.
"""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import tarfile
import tempfile
import urllib.request
import zipfile

VERSION = "1.32.0"
ARTIFACTS = {
    "x86_64-unknown-linux-gnu": ("linux-x64", "tgz", 13425244, "bb169b7e374731730d2ae406fb39de7be4b315f413a9132efe896261c31bb503"),
    "aarch64-unknown-linux-gnu": ("linux-aarch64", "tgz", 11167120, "81a46251dd90da4122f4b9ceb4433f836fbc79ee1eddffca7c09033af81a1939"),
    "aarch64-apple-darwin": ("osx-arm64", "tgz", 38721388, "8ddca23f532b9d4fbb279ba9b08dab6c0ac94fdc9aec2eb44a1db7049216c043"),
    "x86_64-pc-windows-msvc": ("win-x64", "zip", 96945131, "aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127"),
}


def host_target():
    system = platform.system()
    machine = platform.machine().lower()
    arm = machine in ("arm64", "aarch64")
    x64 = machine in ("x86_64", "amd64")
    if system == "Linux" and (arm or x64):
        return "aarch64-unknown-linux-gnu" if arm else "x86_64-unknown-linux-gnu"
    if system == "Darwin" and arm:
        return "aarch64-apple-darwin"
    if system == "Windows" and x64:
        return "x86_64-pc-windows-msvc"
    raise SystemExit("No pinned native runtime for this host; supply --target or provision ONNX Runtime 1.32 yourself")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=ARTIFACTS, default=os.environ.get("TARGET"))
    parser.add_argument("--output", type=Path)
    parser.add_argument("--include-headers", action="store_true", help="also provision pinned C headers for the native provider regression")
    args = parser.parse_args()
    target = args.target or host_target()
    name, extension, size, digest = ARTIFACTS[target]
    root = f"onnxruntime-{name}-{VERSION}"
    url = f"https://github.com/microsoft/onnxruntime/releases/download/v{VERSION}/{root}.{extension}"
    output = (args.output or Path("target") / "onnxruntime" / target).resolve()
    output.mkdir(parents=True, exist_ok=True)
    archive_path = output / f"{root}.{extension}"
    cached = archive_path.is_file()
    if cached:
        data = archive_path.read_bytes()
    else:
        request = urllib.request.Request(url, headers={"User-Agent": "tashkeel-rs runtime setup"})
        with urllib.request.urlopen(request, timeout=180) as response:
            data = response.read(size + 1)
    if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
        raise SystemExit(f"ONNX Runtime archive size or SHA-256 mismatch: {archive_path}")
    # Keep an existing installation usable if extraction or any write fails.
    with tempfile.TemporaryDirectory(dir=output) as directory:
        staging = Path(directory)
        if not cached:
            (staging / archive_path.name).write_bytes(data)
        installed, supporting = extract(data, staging, root, name, extension, args.include_headers)
        manifest = {"version": VERSION, "target": target, "url": url, "sha256": digest}
        (staging / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        if not cached:
            (staging / archive_path.name).replace(archive_path)
        for relative in (*supporting, installed, "manifest.json"):
            destination = output / relative
            destination.parent.mkdir(exist_ok=True)
            (staging / relative).replace(destination)
    runtime = output / installed
    if os.environ.get("GITHUB_ENV"):
        with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as env:
            env.write(f"ORT_DYLIB_PATH={runtime}\nTASHKEEL_RUNTIME_DIR={output}\n")
            if args.include_headers:
                env.write(f"TASHKEEL_TEST_ORT_INCLUDE_DIR={output / 'include'}\n")
    print(runtime)


def extract(data, output, root, name, extension, include_headers):
    if name.startswith("linux"):
        library, installed = f"lib/libonnxruntime.so.{VERSION}", "libonnxruntime.so"
    elif name.startswith("osx"):
        library, installed = f"lib/libonnxruntime.{VERSION}.dylib", "libonnxruntime.dylib"
    else:
        library, installed = "lib/onnxruntime.dll", "onnxruntime.dll"
    selected = {library: installed, "LICENSE": "ONNXRUNTIME-LICENSE", "ThirdPartyNotices.txt": "ONNXRUNTIME-NOTICES"}
    if include_headers:
        (output / "include").mkdir(exist_ok=True)
        for header in ("onnxruntime_c_api.h", "onnxruntime_ep_c_api.h", "onnxruntime_error_code.h"):
            selected[f"include/{header}"] = f"include/{header}"
    # Read only specific files; archive paths never become output paths.
    if extension == "zip":
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            for source, destination in selected.items():
                (output / destination).write_bytes(archive.read(f"{root}/{source}"))
    else:
        with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
            for source, destination in selected.items():
                # Microsoft's macOS archive prefixes member names with ./;
                # Linux archives use the root directory directly.
                try:
                    member = archive.getmember(f"{root}/{source}")
                except KeyError:
                    member = archive.getmember(f"./{root}/{source}")
                stream = archive.extractfile(member)
                if stream is None:
                    raise SystemExit(f"Missing runtime file: {source}")
                (output / destination).write_bytes(stream.read())
    return installed, [name for name in selected.values() if name != installed]


if __name__ == "__main__":
    main()
