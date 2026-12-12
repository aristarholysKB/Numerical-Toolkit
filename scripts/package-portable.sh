#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'HELP'
Usage: scripts/package-portable.sh [--binaries DIR] [--platform linux-x86_64|windows-x64] [--output-dir DIR]
Build and package NTK for native Linux, or stage release binaries and the SDK library.
--output-dir is the parent for the versioned directory, archive and checksum.
HELP
}
repo_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
platform=linux-x86_64
output_dir="$repo_dir/portable"
binary_dir=
while (($#)); do
  case $1 in
    --help|-h) usage; exit 0 ;;
    --platform) platform=${2:?Missing platform}; shift 2 ;;
    --output-dir) output_dir=${2:?Missing output directory}; shift 2 ;;
    --binaries) binary_dir=${2:?Missing binary directory}; shift 2 ;;
    *) usage >&2; exit 2 ;;
  esac
done
case $platform in
  linux-x86_64) suffix=; extension=tar.gz; format='ELF 64-bit.*x86-64' ;;
  windows-x64) suffix=.exe; extension=zip; format='PE32\+.*x86-64' ;;
  *) usage >&2; exit 2 ;;
esac
version=$(awk '/^\[workspace.package\]/{found=1; next} found && /^version = /{gsub(/"/, "", $3); print $3; exit}' "$repo_dir/Cargo.toml")
[[ -n $version ]] || { echo 'Missing workspace version' >&2; exit 1; }
folder="NTK-Portable-$version-$platform"
archive_platform=${platform/linux-x86_64/linux-x64}
archive="ntk-$version-$archive_platform.$extension"
mkdir -p -- "$output_dir"
output_dir=$(cd -- "$output_dir" && pwd)
for name in "$folder" "$archive" "$archive.sha256"; do
  if [[ -e "$output_dir/$name" || -L "$output_dir/$name" ]]; then
    echo "Already exists: $output_dir/$name. Choose a new --output-dir." >&2
    exit 1
  fi
done
if [[ -z $binary_dir ]]; then
  if [[ $platform != linux-x86_64 || $(uname -sm) != 'Linux x86_64' ]]; then
    echo 'Specify --binaries containing the release executables and SDK library for the selected platform.' >&2
    exit 2
  fi
  (cd -- "$repo_dir" && cargo build --release --locked -p ntk-gui -p ntk-cli -p ntk-sdk)
  binary_dir=${CARGO_TARGET_DIR:-"$repo_dir/target"}
  if [[ $binary_dir != /* ]]; then binary_dir="$repo_dir/$binary_dir"; fi
  binary_dir="$binary_dir/release"
fi
staging=$(mktemp -d -- "$output_dir/.ntk-package.XXXXXXXX")
trap 'rm -rf -- "$staging"' EXIT
package="$staging/$folder"
mkdir -p -- "$package"/{adapters,config,examples,experiments,results,logs,docs,benchmarks,scripts}
for app in ntk ntk-cli; do
  name="$app$suffix"
  if ! file -b -- "$binary_dir/$name" | grep -Eq "$format"; then
    echo "Expected $platform executable: $binary_dir/$name" >&2
    exit 1
  fi
  install -m 755 -- "$binary_dir/$name" "$package/$name"
done
if [[ $platform == linux-x86_64 ]]; then
  library=libntk_sdk.so
else
  library=ntk_sdk.dll
fi
if ! file -b -- "$binary_dir/$library" | grep -Eq "$format"; then
  echo "Expected $platform SDK library: $binary_dir/$library" >&2
  exit 1
fi
install -m 755 -- "$binary_dir/$library" "$package/$library"
for dir in include python examples schema; do
  mkdir -p -- "$package/sdk/$dir"
done
install -m 644 -- "$repo_dir/sdk/include/ntk.h" "$package/sdk/include/"
install -m 644 -- "$repo_dir/sdk/python/"{ntk,curve}.py "$package/sdk/python/"
install -m 644 -- "$repo_dir/sdk/examples/"{study.c,root.py} "$package/sdk/examples/"
install -m 644 -- "$repo_dir/sdk/schema/"*.json "$package/sdk/schema/"
if [[ $platform == windows-x64 ]]; then
  mkdir -p -- "$package/sdk/lib"
  if [[ -f "$binary_dir/libntk_sdk.dll.a" ]]; then
    install -m 644 -- "$binary_dir/libntk_sdk.dll.a" "$package/sdk/lib/"
  else
    install -m 644 -- "$binary_dir/ntk_sdk.dll.lib" "$package/sdk/lib/ntk_sdk.lib"
  fi
fi
install -m 644 -- "$repo_dir/portable/README.md" "$package/README.txt"
install -m 644 -- "$repo_dir/LICENSE" "$package/LICENSE-existing.txt"
install -m 644 -- "$repo_dir/examples/solver-request.json" "$repo_dir/examples/cluster.json" "$package/examples/"
cp -R -- "$repo_dir/examples/approx" "$repo_dir/examples/studies" "$package/examples/"
cp -R -- "$repo_dir/adapters/." "$package/adapters/"
install -m 644 -- "$repo_dir/docs/"*.md "$repo_dir/docs/"*.txt "$package/docs/"
install -m 644 -- "$repo_dir/"{README.md,CHANGELOG.md,DEVELOPMENT_STATE.md,LICENSE,STATUS.md,STATUS-0.{1,2,3,4,5}.md} "$package/"
for dataset in heater-demo latest desktop-0.2 solver-connect-0.3 numerical-0.4 advanced-0.5 sdk-1.0 execution-1.4 hardware-1.4.1 adaptive-1.4.2 uncertainty-1.5 calibration-1.6 cluster-1.7 mesh-1.8 workflow-1.9 workflow-2.0; do
  cp -R -- "$repo_dir/benchmarks/$dataset" "$package/benchmarks/"
done
cp -R -- "$repo_dir/benchmarks/adaptive-1.3" "$package/benchmarks/"
install -m 644 -- "$repo_dir/benchmarks/"{build.json,environment.json,memory.json,reference-scipy.md,reference-scipy.json} "$package/benchmarks/"
cp -R -- "$repo_dir/benchmarks/engineering-1.2" "$package/benchmarks/"
cp -R -- "$repo_dir/benchmarks/surrogate-1.1" "$package/benchmarks/"
install -m 644 -- "$repo_dir/scripts/"{diagnose-comsol-launch,validate-scipy,validate-supervision,validate-mesh,validate-workflow,benchmark-execution,benchmark-scientific}.py "$package/scripts/"
# Count regular file payload bytes, independent of filesystem block size.
size=$(find "$package" -type f -printf '%s\n' | awk '{sum += $1} END {printf "%.0f\n", sum}')
if ((size > 50000000)); then echo "Portable payload exceeds 50 MB: $size bytes" >&2; exit 1; fi
if [[ $platform == linux-x86_64 ]]; then
  tar -czf "$staging/$archive" -C "$staging" "$folder"
else
  (cd -- "$staging" && zip -q -r "$archive" "$folder")
fi
(cd -- "$staging" && sha256sum -- "$archive" > "$archive.sha256")
# Reserve our destination so concurrent packaging cannot merge files into an existing workspace.
mkdir -- "$output_dir/$folder"
mv -- "$package"/* "$output_dir/$folder/"
for name in "$archive" "$archive.sha256"; do
  mv -nT -- "$staging/$name" "$output_dir/$name"
  if [[ -e "$staging/$name" ]]; then echo "Already exists: $output_dir/$name" >&2; exit 1; fi
done
printf 'Payload: %s bytes\nArchive: %s\n' "$size" "$output_dir/$archive"
