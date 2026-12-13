"""Check all file roles before creating a model or starting evaluation."""


def check_output_paths(parser, *, inputs, outputs):
    paths = set()
    files = set()
    # Register every input before any output. Two inputs may name the same
    # file, and a report must also stay distinct from other generated files.
    for writing, group in ((False, inputs), (True, outputs)):
        for path in group:
            if path is None:
                continue
            resolved = path.resolve()
            try:
                info = resolved.stat()
            except FileNotFoundError:
                identity = None
            else:
                identity = (info.st_dev, info.st_ino)
            if writing and (resolved in paths or identity in files):
                parser.error(f"output paths must be distinct and must not overwrite inputs: {path}")
            paths.add(resolved)
            if identity is not None:
                files.add(identity)
