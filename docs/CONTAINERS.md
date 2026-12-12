# CPU-only containers

To use a prebuilt image, download its compressed archive and `OCI-SHA256SUMS` from the 2.0.0 release. For the runtime image, run `podman load -i ntk-core-2.0.0.tar.gz`. For the build image, run `podman load -i ntk-builder-2.0.0.tar.gz`. [Release assets](https://github.com/aristarholysKB/Numerical-Toolkit/releases/tag/v2.0.0)

Build from the repository root on DEV-01. The two stages use the checked-in dependency lock and digest-pinned base images. The builder contains Rust 1.94.0 and the compiled headless CLI and SDK. The Debian runtime runs as UID 65532, with the CLI as PID 1, and includes the SDK, examples and license notices.

```sh
podman build -f Containerfile --target builder -t ntk-builder:2.0.0 .
podman build -f Containerfile --target core -t ntk-core:2.0.0 .
bash scripts/check-containers.sh podman
mkdir -p results
podman run --rm --userns=keep-id --user "$(id -u):$(id -g)" --network none \
  -v "$PWD/results:/work:Z" ntk-core:2.0.0 \
  approx /usr/share/ntk/examples/approx/rates.csv --all --plot --plot-file /work/rates.svg --output /work/rates.json
```

With Docker, use `docker build` for both stages and `docker run --rm --user "$(id -u):$(id -g)" -v "$PWD/results:/work" …` on a conventional Linux daemon. For rootless engines, select a host directory writable by the mapped UID. An HTTPS proxy with a private CA can supply the trusted CA bundle using `--secret id=cargo_ca,src=/path/to/combined-ca.pem`. The build reads it through a temporary secret mount.

For SRV-01 an operator can load a standard OCI archive with `podman load -i ntk-core.oci.tar`. Create one with `podman save --format oci-archive -o ntk-core.oci.tar ntk-core:2.0.0`. Another distribution option is to tag a reviewed image as `ghcr.io/aristarholyskb/ntk-core:2.0.0` and push it with an authorized registry account. EST-01 and HPC-01 can use the native Windows ZIP. The numerical workload requires a CPU. Solver installation and licensing belong on the operator's selected execution host. No infrastructure changes are required for an offline container demonstration.
