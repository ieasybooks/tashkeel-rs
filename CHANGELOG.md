# Changelog

## [0.1.1](https://github.com/ieasybooks/tashkeel-rs/compare/v0.1.0...v0.1.1) (2026-12-13)


### Bug Fixes

* **cli:** describe the platform-specific runtime search rules ([8591853](https://github.com/ieasybooks/tashkeel-rs/commit/85918532e65eaa8b38e788576024b918ef28790d))
* **cli:** report stream failures without panicking or losing exit status ([045230c](https://github.com/ieasybooks/tashkeel-rs/commit/045230c3b255265eb9af675e6486c4d91e71eeb1))
* **deps:** refresh withdrawn and outdated JSON and URL dependencies ([06a7b76](https://github.com/ieasybooks/tashkeel-rs/commit/06a7b760461f6dc99184fd2bce0f14a7ec5b5e0e))
* **deps:** retain DOCX text directly in the bounded quick-xml pass ([8d04704](https://github.com/ieasybooks/tashkeel-rs/commit/8d0470445e9b5071aaba99c62c65c84afe59e49b))
* **deps:** update zstd and scope the new zip advisory ([d8e827f](https://github.com/ieasybooks/tashkeel-rs/commit/d8e827fb4555b5b896323c7a0fe31edb10e36d28))
* **docx:** account for the UTF-8 BOM when patching Word XML ([eaef38b](https://github.com/ieasybooks/tashkeel-rs/commit/eaef38b636a34b026f4f67f1459c840596bcb4e8))
* **docx:** bound retained edits during paragraph traversal ([f274b6a](https://github.com/ieasybooks/tashkeel-rs/commit/f274b6a2a4137d1fc45deff3a36146ab656e12f2))
* **docx:** check XML declaration placement and literal CDATA terminators ([88f46fa](https://github.com/ieasybooks/tashkeel-rs/commit/88f46fada41f4666828c1a0e18d18f2a7d7c4723))
* **docx:** keep text boxes in field instructions unchanged ([71f6ee3](https://github.com/ieasybooks/tashkeel-rs/commit/71f6ee357e3ca5723bdf9d9b18e053d68689ef9c))
* **docx:** reject malformed alternate content before selecting a branch ([5569cc1](https://github.com/ieasybooks/tashkeel-rs/commit/5569cc14315045a71a58c43fad5d464bbae03484))
* **docx:** reject mark edits that change visible Word whitespace ([23e8c8a](https://github.com/ieasybooks/tashkeel-rs/commit/23e8c8af6d1a66cf42d656b5eebf4f7195996323))
* **docx:** validate qualified XML names and reserved namespace bindings ([a92bb84](https://github.com/ieasybooks/tashkeel-rs/commit/a92bb8454943284eae50a549b71530cc588c14b2))
* **docx:** validate XML declarations and processing instructions ([abdd2a7](https://github.com/ieasybooks/tashkeel-rs/commit/abdd2a73b74ed2c35fb6c9d547b97b7d5e07f797))
* **models:** reject non-file model paths before opening a stream ([710e718](https://github.com/ieasybooks/tashkeel-rs/commit/710e718ef85f6df6b9edf1b4e489684f50b47640))
* preserve Word text, bound document edits and handle CLI failures ([d1900d3](https://github.com/ieasybooks/tashkeel-rs/commit/d1900d3f4df86b11f73b105c19827cb7ab747f7e))
* protect runtime installs, model inputs and visible DOCX spacing ([bc6b06c](https://github.com/ieasybooks/tashkeel-rs/commit/bc6b06ce6f95d1ed0dbe68b52339b2fc9c03c401))
* **setup:** reject unsupported hosts before choosing an x64 runtime ([a0bf358](https://github.com/ieasybooks/tashkeel-rs/commit/a0bf358fa9addbee0aadc82b0d14e99d07db7c9e))
* **setup:** stage verified runtime files before replacing the installation ([86e665b](https://github.com/ieasybooks/tashkeel-rs/commit/86e665bf18f8f6b66e960a84c68f8f5d5368caa0))
* **tools:** reject aliased model inputs, predictions and reports before writing ([f87e38f](https://github.com/ieasybooks/tashkeel-rs/commit/f87e38fe749245b7399f55f15846145b85b4aeca))

## 0.1.0 (2026-10-26)


### Features

* add CPU Arabic diacritization library and CLI ([1352ac3](https://github.com/ieasybooks/tashkeel-rs/commit/1352ac3d818f272e26221e479dabc1f202421857))
* add CPU Arabic diacritization library and CLI ([a42fe33](https://github.com/ieasybooks/tashkeel-rs/commit/a42fe3312811a50e8b5fc0545848485db8c8f53b))


### Bug Fixes

* bound DOCX metadata and resolve case-equivalent parts ([c364810](https://github.com/ieasybooks/tashkeel-rs/commit/c3648103ebfb0366932f82f005ee34296b501cd9))
* bound XML namespaces and correct platform setup checks ([58a2c30](https://github.com/ieasybooks/tashkeel-rs/commit/58a2c300afbd2b1255b69d6958c967dcce0165cc))
* restrict Windows runtime dependency loading ([3a23cd9](https://github.com/ieasybooks/tashkeel-rs/commit/3a23cd9ccea995a93418decddb1127a107f123ed))
* select built-in CPU provider for shared environments ([b71e3b0](https://github.com/ieasybooks/tashkeel-rs/commit/b71e3b04f9e391822bfe122f124f2ec49fbad3c0))
* share host ort environments and restrict macOS loading ([cfd63e3](https://github.com/ieasybooks/tashkeel-rs/commit/cfd63e3377ec8e67dba6061a11b792c1dd95368e))
