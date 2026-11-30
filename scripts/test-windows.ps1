[CmdletBinding()]
param(
    [ValidateSet('Cpu', 'Gpu', 'All')]
    [string]$Mode = 'Cpu',
    [string]$Suite,
    [string]$Filter,
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repo = Split-Path -Parent $PSScriptRoot
$cargo = Get-Command cargo.exe -CommandType Application -ErrorAction SilentlyContinue |
    Select-Object -First 1
$cargoPath = if ($cargo) { $cargo.Source } else { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
if (!(Test-Path -LiteralPath $cargoPath -PathType Leaf)) {
    Write-Host '[ECHEC] Cargo introuvable. Lancer scripts/check-windows.ps1.'
    exit 1
}

$logDir = Join-Path $repo 'target\validation'
$null = New-Item -ItemType Directory -Force -Path $logDir
$log = Join-Path $logDir ("tests-{0}-{1}.log" -f (Get-Date -Format 'yyyyMMdd-HHmmss-fff'), $PID)
$cargoArgs = @('test', '--locked', '--quiet')
if ($Offline) { $cargoArgs += '--offline' }
if ($Suite) { $cargoArgs += @('--test', $Suite) }
$cargoArgs += '--'
if ($Mode -eq 'Gpu') { $cargoArgs += '--ignored' }
if ($Mode -eq 'All') { $cargoArgs += '--include-ignored' }
if ($Mode -ne 'Cpu') { $cargoArgs += @('--show-output', '--test-threads=1') }
if ($Filter) { $cargoArgs += $Filter }

Push-Location -LiteralPath $repo
try {
    # Windows PowerShell peut transformer stderr natif en erreurs non terminantes.
    $ErrorActionPreference = 'Continue'
    & $cargoPath @cargoArgs *> $log
    $cargoExit = $LASTEXITCODE
} finally {
    $ErrorActionPreference = 'Stop'
    Pop-Location
}

$passed = 0
$failed = 0
$ignored = 0
$results = Select-String -LiteralPath $log -Pattern 'test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored'
foreach ($result in $results) {
    $groups = $result.Matches[0].Groups
    $passed += [int]$groups[1].Value
    $failed += [int]$groups[2].Value
    $ignored += [int]$groups[3].Value
}
$adapters = Select-String -LiteralPath $log -Pattern 'GPU headless : .+' |
    ForEach-Object { $_.Matches[0].Value } | Sort-Object -Unique
$label = if ($Suite) { "$Mode/$Suite" } else { $Mode }
$summary = "$label - $passed reussis, $failed echoues, $ignored ignores"
if ($cargoExit -ne 0) {
    Write-Host "[ECHEC] $summary"
    $diagnostics = Select-String -LiteralPath $log -Pattern '^(?:cargo\.exe : )?error(?:\[\w+\])?:' |
        Select-Object -First 8 -ExpandProperty Line
    if ($failed -gt 0 -or !$diagnostics) {
        $diagnostics = Get-Content -LiteralPath $log -Tail 30
    }
    $diagnostics | ForEach-Object { Write-Host $_ }
} elseif ($passed -eq 0 -or ($Mode -ne 'Cpu' -and !$adapters)) {
    Write-Host "[ECHEC] $summary"
    if ($passed -eq 0) { Write-Host 'Aucun test execute pour cette selection.' }
    if ($Mode -ne 'Cpu' -and !$adapters) { Write-Host 'Aucun adaptateur GPU rapporte par les tests.' }
    $cargoExit = 1
} else {
    Write-Host "[OK] $summary"
}
$adapters | ForEach-Object { Write-Host $_ }
Write-Host "Journal : $log"
exit $cargoExit
