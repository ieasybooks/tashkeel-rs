# Dependencies and notices

The application and library are MIT licensed. ONNX Runtime is MIT licensed. Model licenses and attribution remain separate from the application's license; see [models](models.md) and `licenses/`. The published library also includes [tokenizer/fixture notices](../crates/tashkeel/THIRD-PARTY-NOTICES.md) and both upstream license texts.

The release workflow generates complete Rust dependency notices with `cargo about` and includes the pinned ONNX Runtime archive's license and third-party notices. The DOCX parser uses `quick-xml` and the workspace's `zip` dependency for in-memory processing. `cargo deny --locked check` checks the dependency graph without advisory exceptions.
