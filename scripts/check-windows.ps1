[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$script:missing = $false

function Show-Check([string]$Name, [bool]$Ready, [string]$Detail) {
    if ($Ready) {
        Write-Host "[OK] $Name - $Detail"
    } else {
        Write-Host "[MANQUANT] $Name - $Detail"
        $script:missing = $true
    }
}

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    Show-Check 'Windows' $false 'Executer ce script avec PowerShell sous Windows'
    exit 1
}

$repo = Split-Path -Parent $PSScriptRoot
$config = Get-Content -LiteralPath (Join-Path $repo 'rust-toolchain.toml') -Raw
$channel = [regex]::Match($config, '(?m)^\s*channel\s*=\s*"([^"]+)"').Groups[1].Value
if (!$channel) { throw 'Version Rust introuvable dans rust-toolchain.toml.' }
$toolchain = "$channel-x86_64-pc-windows-msvc"

foreach ($name in @('git', 'rustup', 'cargo', 'rustc')) {
    $command = Get-Command "$name.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
    Show-Check $name ($null -ne $command) $(if ($command) { $command.Source } else { 'Absent du PATH' })
}

$rustup = Get-Command rustup.exe -ErrorAction SilentlyContinue | Select-Object -First 1
$installed = $false
if ($rustup) {
    # Sortir du depot pour eviter la selection automatique de son override Rust.
    Push-Location ([IO.Path]::GetTempPath())
    try {
        $toolchains = & $rustup.Source toolchain list
        $installed = $LASTEXITCODE -eq 0 -and [bool]($toolchains -match "^$([regex]::Escape($toolchain))(\s|$)")
    } finally {
        Pop-Location
    }
}
Show-Check 'Chaine Rust' $installed $toolchain

if ($installed) {
    foreach ($probe in @(
        @{ Name = 'rustc'; Arguments = @('rustc', '--version') },
        @{ Name = 'cargo'; Arguments = @('cargo', '--version') },
        @{ Name = 'rustfmt'; Arguments = @('cargo', 'fmt', '--version') },
        @{ Name = 'clippy'; Arguments = @('cargo', 'clippy', '--version') }
    )) {
        $probeArgs = $probe.Arguments
        $version = & $rustup.Source run $toolchain @probeArgs
        Show-Check "$($probe.Name) ($channel)" ($LASTEXITCODE -eq 0) ($version -join ' ')
    }
}

$msvc = $null
$programFiles = ${env:ProgramFiles(x86)}
if (!$programFiles) { $programFiles = $env:ProgramFiles }
$vswhere = Join-Path $programFiles 'Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path -LiteralPath $vswhere -PathType Leaf) {
    $instances = & $vswhere -all -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    foreach ($instance in $instances) {
        $tools = Join-Path $instance 'VC\Tools\MSVC'
        $msvc = Get-ChildItem -LiteralPath $tools -Directory -ErrorAction SilentlyContinue |
            ForEach-Object { Join-Path $_.FullName 'bin\Hostx64\x64' } |
            Where-Object {
                (Test-Path -LiteralPath (Join-Path $_ 'cl.exe') -PathType Leaf) -and
                (Test-Path -LiteralPath (Join-Path $_ 'link.exe') -PathType Leaf)
            } | Select-Object -First 1
        if ($msvc) { break }
    }
}
Show-Check 'MSVC x64' ($null -ne $msvc) $(if ($msvc) { $msvc } else { 'cl.exe et link.exe via Developpement Desktop en C++' })

$kitsKey = 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows Kits\Installed Roots'
$kits = Get-ItemPropertyValue -LiteralPath $kitsKey -Name KitsRoot10 -ErrorAction SilentlyContinue
if (!$kits) { $kits = Join-Path $programFiles 'Windows Kits\10' }
$sdk = Get-ChildItem -LiteralPath (Join-Path $kits 'Lib') -Directory -ErrorAction SilentlyContinue |
    Where-Object {
        (Test-Path -LiteralPath (Join-Path $_.FullName 'um\x64\kernel32.lib') -PathType Leaf) -and
        (Test-Path -LiteralPath (Join-Path $_.FullName 'ucrt\x64\ucrt.lib') -PathType Leaf)
    } | Select-Object -First 1
Show-Check 'SDK Windows x64' ($null -ne $sdk) $(if ($sdk) { $sdk.FullName } else { 'kernel32.lib et ucrt.lib requis dans une meme version du SDK' })

Write-Host ''
Write-Host 'Controles a lancer depuis la racine du depot une fois les prerequis presents'
Write-Host '  cargo fmt --check'
Write-Host '  cargo clippy --locked --all-targets -- -D warnings'
Write-Host '  cargo test --locked'
Write-Host '  cargo test --locked -- --ignored --show-output'
Write-Host '  cargo build --locked --release'
Write-Host 'La disponibilite du GPU se verifie en executant les tests GPU.'
Write-Host 'Resume court et journal : .\scripts\test-windows.ps1 -Mode Gpu -Suite phase4_tests'

if ($script:missing) { exit 1 }
exit 0
