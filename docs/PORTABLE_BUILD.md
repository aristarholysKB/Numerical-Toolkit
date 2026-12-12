# Building the portable kit

The kit contains the native GUI, CLI, SDK, headers, Python wrapper, examples, solver profiles, studies, English manuals and benchmark data. SQLite is linked into the executable. Rust, Java and Python are unnecessary for standalone numerical runs. External solvers retain their own installation and license requirements.

Use the version in the workspace manifest. Local development packages and hashes are produced outside Git. A published asset requires a separate authorized release. For the 2.0.0 configuration check, run `python3 scripts/validate-workflow.py --kit /path/to/extracted-kit` on the build workstation. The packaged application itself has no Python dependency.

## Linux x86_64

Use stable Rust, a system C compiler, pkg-config, X11/Wayland and OpenGL libraries required by eframe/glutin/winit. The packager needs Bash, GNU coreutils, file and tar. Build and verify with the project lockfile.

```sh
cargo build --release --workspace --locked
bash scripts/package-portable.sh --binaries target/release --output-dir dist
cd dist
sha256sum -c ntk-*-linux-x64.tar.gz.sha256
```

The GUI requires a graphical session, a compatible glibc runtime and an OpenGL driver. Hosted verification uses Ubuntu 24.04 with Xvfb. From a different Linux distribution, check the binary's dynamic dependencies and glibc requirements on the target machine before deployment.

## Windows x64

Use stable Rust, the x86_64-pc-windows-msvc target, Visual Studio C++ build tools and the Windows SDK. The native packager builds a static MSVC runtime and includes the import library for C clients.

```powershell
.\scripts\package-portable.ps1 -OutputDir dist
Get-FileHash .\dist\ntk-*-windows-x64.zip -Algorithm SHA256
```

Compare the digest with the adjacent `.sha256` file. Windows requires a working OpenGL driver. To package prebuilt binaries, supply `-Binaries DIR`. The Bash packager also accepts `--platform windows-x64 --binaries DIR` and verifies the PE architecture before creating a ZIP. Cross-compilation and native Windows runtime verification are separate steps.

Each packager creates a versioned directory, an archive and a checksum under the selected output directory. It refuses to overwrite an existing workspace. The uncompressed file payload is limited to 50,000,000 bytes. Extract the complete directory to writable storage. The default GUI database is `experiments/ntk.sqlite3` beside the executable. Choose `--workspace PATH` for a different location. [Release procedure](RELEASING.md)
