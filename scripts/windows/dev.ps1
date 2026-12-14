<#
.SYNOPSIS
在 Windows 本地检查、编译和运行 GitComet-IDEA。
.EXAMPLE
.\scripts\windows\dev.ps1 run
.EXAMPLE
.\scripts\windows\dev.ps1 test -Filter workspace::tests
.NOTES
build/run 使用增量调试构建，release 输出 target\release\gitcomet.exe。
preflight 还需要 Python 3、Git Bash 和 jq。clippy 使用与 CI 相同的三个功能组合。
test/ui-test 隔离调用终端的 Git 目录及配置覆盖，结束后恢复环境，不修改用户 Git 配置文件。
#>
param(
    [ValidateSet('doctor', 'check', 'test', 'ui-test', 'preflight', 'clippy', 'build', 'run', 'release')]
    [string]$Mode = 'build',
    [string]$Filter = ''
)

$ErrorActionPreference = 'Stop'
$env:PYTHONUTF8 = '1'
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
# A long-running terminal may predate installation of the native tools.
$persistedPath = @(
    [Environment]::GetEnvironmentVariable('Path', 'Machine'),
    [Environment]::GetEnvironmentVariable('Path', 'User')
) -join ';'
$env:PATH = "$persistedPath;$env:PATH"
$cargoBin = Join-Path $env:USERPROFILE '.cargo/bin'
if (Test-Path -LiteralPath $cargoBin) {
    $env:PATH = "$cargoBin;$env:PATH"
}
# Prefer Git Bash to the WindowsApps WSL shim for the repository's shell checks.
$gitBashBin = Join-Path $env:ProgramFiles 'Git/bin'
if (Test-Path -LiteralPath (Join-Path $gitBashBin 'bash.exe')) {
    $env:PATH = "$gitBashBin;$env:PATH"
}
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
if (Test-Path -LiteralPath $vswhere) {
    $vsRoot = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($vsRoot) {
        foreach ($relativeBin in @(
            'Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin',
            'Common7/IDE/CommonExtensions/Microsoft/CMake/Ninja'
        )) {
            $toolBin = Join-Path $vsRoot $relativeBin
            if (Test-Path -LiteralPath $toolBin) { $env:PATH = "$toolBin;$env:PATH" }
        }
    }
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Rust is not installed. Install rustup, then run this script again.'
}
$seenPaths = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::OrdinalIgnoreCase)
$env:PATH = ($env:PATH -split ';' | Where-Object { $_ -and $seenPaths.Add($_) }) -join ';'
if (-not $env:CARGO_BUILD_JOBS) {
    $env:CARGO_BUILD_JOBS = [string][Math]::Min([Environment]::ProcessorCount, 12)
}

function Invoke-IsolatedGitTests([string[]]$CargoArguments) {
    # Test repositories must not inherit the caller's Git discovery or config
    # overlays. Only this invocation's process environment changes.
    $testEnvironmentNames = @(
        'GIT_DIR', 'GIT_COMMON_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE',
        'GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES',
        'GIT_CONFIG', 'GIT_CONFIG_COUNT', 'GIT_CONFIG_PARAMETERS',
        'GIT_CONFIG_GLOBAL', 'GIT_CONFIG_SYSTEM', 'GIT_CONFIG_NOSYSTEM'
    ) + @(Get-ChildItem Env: | Where-Object Name -Match '^GIT_CONFIG_(KEY|VALUE)_\d+$' | ForEach-Object Name)
    $savedTestEnvironment = @{}
    foreach ($environmentName in $testEnvironmentNames) {
        $savedTestEnvironment[$environmentName] = [Environment]::GetEnvironmentVariable($environmentName, 'Process')
    }
    $testEnvironmentDirectory = Join-Path $repoRoot 'target/test-env'
    [IO.Directory]::CreateDirectory($testEnvironmentDirectory) | Out-Null
    $testConfigFile = Join-Path $testEnvironmentDirectory ([Guid]::NewGuid().ToString('N') + '.gitconfig')
    [IO.File]::WriteAllText($testConfigFile, '')
    try {
        foreach ($environmentName in $testEnvironmentNames) {
            Remove-Item -LiteralPath ('Env:' + $environmentName) -ErrorAction SilentlyContinue
        }
        $env:GIT_CONFIG_GLOBAL = $testConfigFile
        $env:GIT_CONFIG_NOSYSTEM = '1'
        & cargo @CargoArguments
        $testExitCode = $LASTEXITCODE
    } finally {
        foreach ($environmentName in $testEnvironmentNames) {
            if ($null -eq $savedTestEnvironment[$environmentName]) {
                Remove-Item -LiteralPath ('Env:' + $environmentName) -ErrorAction SilentlyContinue
            } else {
                Set-Item -LiteralPath ('Env:' + $environmentName) -Value $savedTestEnvironment[$environmentName]
            }
        }
        Remove-Item -LiteralPath $testConfigFile
    }
    $global:LASTEXITCODE = $testExitCode
}

Push-Location -LiteralPath $repoRoot
try {
    switch ($Mode) {
        'doctor' {
            foreach ($tool in @('rustc', 'cargo', 'cmake', 'ninja', 'nasm', 'python', 'jq', 'git')) {
                if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "Missing tool: $tool" }
                & $tool --version
                if ($LASTEXITCODE) { exit $LASTEXITCODE }
            }
            if (-not $vsRoot) { throw 'MSVC Build Tools were not found.' }
            Write-Output "MSVC Build Tools: $vsRoot"
            & git lfs version
        }
        'check' { & cargo check --locked -p gitcomet --bin gitcomet }
        'preflight' { & python -u scripts/dev/preflight.py }
        'clippy' {
            & cargo clippy --locked -p gitcomet-core -p gitcomet-diagrams -p gitcomet-state -p gitcomet-git-gix -p gitcomet-tree-sitter-alloc -p difftastic -- -D warnings
            if ($LASTEXITCODE) { exit $LASTEXITCODE }
            & cargo clippy --locked -p gitcomet -p gitcomet-app --no-default-features --features gix -- -D warnings
            if ($LASTEXITCODE) { exit $LASTEXITCODE }
            & cargo clippy --locked -p gitcomet-http -p gitcomet-ui-kit -p gitcomet-extension-api -p gitcomet-extension-example -p gitcomet-ui-gpui -p gitcomet-app -- -D warnings
        }
        'test' {
            $testArguments = @('test', '--locked', '-p', 'gitcomet-base', '-p', 'gitcomet-core', '-p', 'gitcomet-state', '--lib')
            if ($Filter) { $testArguments += $Filter }
            Invoke-IsolatedGitTests $testArguments
        }
        'ui-test' {
            # Reuse normal build settings, without optimizing the large UI test harness.
            $testArguments = @('test', '--locked', '--profile', 'dev', '-p', 'gitcomet-ui-gpui', '--lib')
            if ($Filter) { $testArguments += $Filter }
            # Each UI test starts background executors and Git processes. Keep
            # the local default bounded; respect an explicit user override.
            if (-not $env:RUST_TEST_THREADS) {
                $env:RUST_TEST_THREADS = [string][Math]::Min([Environment]::ProcessorCount, 4)
            }
            Invoke-IsolatedGitTests $testArguments
        }
        'build' { & cargo build --locked -p gitcomet --bin gitcomet }
        'run' { & cargo run --locked -p gitcomet --bin gitcomet }
        'release' { & cargo build --locked --release -p gitcomet --bin gitcomet }
    }
    $buildExitCode = $LASTEXITCODE
    if ($buildExitCode -eq 0 -and $Mode -in @('build', 'release')) {
        $profileDirectory = if ($Mode -eq 'release') { 'release' } else { 'debug' }
        $binaryDirectory = Join-Path $repoRoot ("target/" + $profileDirectory)
        Copy-Item -LiteralPath (Join-Path $binaryDirectory 'gitcomet.exe') -Destination (Join-Path $binaryDirectory '枝域 Git.exe') -Force
    }
} finally {
    Pop-Location
}
exit $buildExitCode
