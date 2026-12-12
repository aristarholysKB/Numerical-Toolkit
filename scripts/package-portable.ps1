[CmdletBinding()]
param([string]$OutputDir = "", [string]$Binaries = "")
$ErrorActionPreference = 'Stop'
$RepoDir = Split-Path -Parent $PSScriptRoot
if (-not $OutputDir) { $OutputDir = Join-Path $RepoDir 'portable' }
$OutputDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)
$VersionMatch = [regex]::Match((Get-Content (Join-Path $RepoDir 'Cargo.toml') -Raw), '(?ms)^\[workspace\.package\]\s*\r?\nversion = "([^"]+)"')
if (-not $VersionMatch.Success) { throw 'Missing workspace version.' }
$Version = $VersionMatch.Groups[1].Value
$Folder = "NTK-Portable-$Version-windows-x64"
$Archive = "ntk-$Version-windows-x64.zip"
[IO.Directory]::CreateDirectory($OutputDir) | Out-Null
foreach ($Name in @($Folder, $Archive, "$Archive.sha256")) {
    if (Test-Path -LiteralPath (Join-Path $OutputDir $Name)) { throw "Already exists: $Name. Choose a new -OutputDir." }
}
if (-not $Binaries) {
    if ($env:OS -ne 'Windows_NT') { throw 'Run this build on Windows x64, or specify an existing release directory with -Binaries.' }
    Push-Location $RepoDir
    try {
        & cargo build --release --locked --target x86_64-pc-windows-msvc -p ntk-gui -p ntk-cli -p ntk-sdk
        if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
        $Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
        $Binaries = (Resolve-Path (Join-Path $Target 'x86_64-pc-windows-msvc/release')).Path
    } finally { Pop-Location }
}
$Staging = Join-Path $OutputDir ('.ntk-package-' + [Guid]::NewGuid().ToString('N'))
$Package = Join-Path $Staging $Folder
try {
    foreach ($Dir in @('adapters','config','examples','experiments','results','logs','docs','benchmarks','scripts')) {
        [IO.Directory]::CreateDirectory((Join-Path $Package $Dir)) | Out-Null
    }
    foreach ($Name in @('ntk.exe','ntk-cli.exe','ntk_sdk.dll')) {
        $Binary = Join-Path $Binaries $Name
        $Reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Binary))
        try {
            if ($Reader.ReadUInt16() -ne 0x5a4d) { throw "Invalid DOS signature: $Binary" }
            $Reader.BaseStream.Position = 0x3c
            $Offset = $Reader.ReadUInt32()
            $Reader.BaseStream.Position = $Offset
            if ($Reader.ReadUInt32() -ne 0x4550 -or $Reader.ReadUInt16() -ne 0x8664) { throw "Expected Windows x64 PE: $Binary" }
        } finally { $Reader.Dispose() }
        Copy-Item -LiteralPath $Binary -Destination $Package
    }
    foreach ($Dir in @('include','python','examples','schema','lib')) {
        [IO.Directory]::CreateDirectory((Join-Path $Package "sdk/$Dir")) | Out-Null
    }
    foreach ($File in @('include/ntk.h','python/ntk.py','python/curve.py','examples/study.c','examples/root.py','schema/request-v1.json','schema/response-v1.json')) {
        Copy-Item -LiteralPath (Join-Path $RepoDir "sdk/$File") -Destination (Join-Path $Package "sdk/$File")
    }
    if (Test-Path -LiteralPath (Join-Path $Binaries 'ntk_sdk.dll.lib')) {
        Copy-Item -LiteralPath (Join-Path $Binaries 'ntk_sdk.dll.lib') -Destination (Join-Path $Package 'sdk/lib/ntk_sdk.lib')
    } else {
        Copy-Item -LiteralPath (Join-Path $Binaries 'libntk_sdk.dll.a') -Destination (Join-Path $Package 'sdk/lib')
    }
    Copy-Item -LiteralPath (Join-Path $RepoDir 'portable/README.md') -Destination (Join-Path $Package 'README.txt')
    Copy-Item -LiteralPath (Join-Path $RepoDir 'LICENSE') -Destination (Join-Path $Package 'LICENSE-existing.txt')
    Copy-Item -LiteralPath (Join-Path $RepoDir 'examples/solver-request.json') -Destination (Join-Path $Package 'examples')
    Copy-Item -LiteralPath (Join-Path $RepoDir 'examples/cluster.json') -Destination (Join-Path $Package 'examples')
    Copy-Item -Recurse -LiteralPath (Join-Path $RepoDir 'examples/studies') -Destination (Join-Path $Package 'examples')
    Get-ChildItem -LiteralPath (Join-Path $RepoDir 'adapters') | Copy-Item -Recurse -Destination (Join-Path $Package 'adapters')
    Get-ChildItem -LiteralPath (Join-Path $RepoDir 'docs') -File | Where-Object { $_.Extension -in @('.md','.txt') } | Copy-Item -Destination (Join-Path $Package 'docs')
    Copy-Item -Recurse -LiteralPath (Join-Path $RepoDir 'examples/approx') -Destination (Join-Path $Package 'examples')
    foreach ($File in @('README.md','CHANGELOG.md','DEVELOPMENT_STATE.md','LICENSE','STATUS.md','STATUS-0.1.md','STATUS-0.2.md','STATUS-0.3.md','STATUS-0.4.md','STATUS-0.5.md')) {
        Copy-Item -LiteralPath (Join-Path $RepoDir $File) -Destination $Package
    }
    foreach ($Dataset in @('heater-demo','latest','desktop-0.2','solver-connect-0.3','numerical-0.4','advanced-0.5','sdk-1.0','execution-1.4','hardware-1.4.1','adaptive-1.4.2','uncertainty-1.5','calibration-1.6','cluster-1.7','mesh-1.8','workflow-1.9','workflow-2.0')) {
        Copy-Item -Recurse -LiteralPath (Join-Path $RepoDir "benchmarks/$Dataset") -Destination (Join-Path $Package 'benchmarks')
    }
    Copy-Item -Recurse -LiteralPath (Join-Path $RepoDir 'benchmarks/adaptive-1.3') -Destination (Join-Path $Package 'benchmarks')
    foreach ($Report in @('build.json','environment.json','memory.json','reference-scipy.md','reference-scipy.json')) {
        Copy-Item -LiteralPath (Join-Path $RepoDir "benchmarks/$Report") -Destination (Join-Path $Package 'benchmarks')
    }
    Copy-Item -Recurse -LiteralPath (Join-Path $RepoDir 'benchmarks/engineering-1.2') -Destination (Join-Path $Package 'benchmarks')
    Copy-Item -Recurse -LiteralPath (Join-Path $RepoDir 'benchmarks/surrogate-1.1') -Destination (Join-Path $Package 'benchmarks')
    foreach ($Tool in @('diagnose-comsol-launch','validate-scipy','validate-supervision','validate-mesh','validate-workflow','benchmark-execution','benchmark-scientific')) {
        Copy-Item -LiteralPath (Join-Path $RepoDir "scripts/$Tool.py") -Destination (Join-Path $Package 'scripts')
    }
    $Size = (Get-ChildItem -LiteralPath $Package -Recurse -File | Measure-Object Length -Sum).Sum
    if ($Size -gt 50000000) { throw "Portable payload exceeds 50 MB: $Size bytes" }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $Zip = Join-Path $Staging $Archive
    [IO.Compression.ZipFile]::CreateFromDirectory($Package, $Zip, [IO.Compression.CompressionLevel]::Optimal, $true)
    $Hash = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$Zip.sha256", "$Hash  $Archive`n", [Text.Encoding]::ASCII)
    [IO.Directory]::Move($Package, (Join-Path $OutputDir $Folder))
    foreach ($Name in @($Archive, "$Archive.sha256")) {
        [IO.File]::Move((Join-Path $Staging $Name), (Join-Path $OutputDir $Name))
    }
    Write-Output "Payload: $Size bytes. Archive: $(Join-Path $OutputDir $Archive)"
} finally {
    if (Test-Path -LiteralPath $Staging) { Remove-Item -LiteralPath $Staging -Recurse -Force }
}
