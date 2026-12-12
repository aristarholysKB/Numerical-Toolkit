# NTK 1.0.0 release verification

On December 2, 2026, the two portable archives were restored from `dist/v1.0.0` and attached with their SHA-256 files to the existing release. Their digests match those recorded at the original tag. [Release v1.0.0](https://github.com/AristarhK/Numerical-Toolkit/releases/tag/v1.0.0)

| Archive | Bytes | SHA-256 |
|---|---:|---|
| `ntk-1.0.0-linux-x86_64.tar.gz` | 7420698 | `2b12a70138dc915612b9bae7354e9be29444afade53993148e6d8394dca10eb9` |
| `ntk-1.0.0-windows-x64.zip` | 7579713 | `88c4e4997c557a23fd1288b6a1137683814a4d49f7e0532abc876f98ccbbcfc4` |

Ubuntu 24.04 and Windows Server 2022 x64 runners extracted the archives, checked required files, queried GUI and CLI versions, loaded the SDK and solved x²−2 = 0. Both opened a visible GUI window and checked SQLite integrity in a workspace with spaces and Cyrillic characters. The application ran with development tools removed from its PATH. [Verification and publication](https://github.com/AristarhK/Numerical-Toolkit/actions/runs/46813106211)

The Windows runner used a software Mesa OpenGL driver in its extracted test copy. The published Windows kit uses the host's OpenGL driver. Additional graphics hardware and Windows 10/11 configurations require their own tests.

An anonymous HTTP client downloaded both archives and their checksum files. All four requests returned HTTP 200 and both archive digests matched. A separate rehearsal built from the source tag on Linux GNU and Windows MSVC, packaged both applications, verified their digests and ran the complete portable smoke test with publication disabled. [Source rebuild](https://github.com/AristarhK/Numerical-Toolkit/actions/runs/46813138900) · [Release workflow](https://github.com/AristarhK/Numerical-Toolkit/blob/38ad1d4efb0002a9f030df4d27c2d21a61f4b845/.github/workflows/release.yml) · [Maintainer instructions](RELEASING.md)
