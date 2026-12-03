param([ValidateSet('success','failed-build','missing-record','changed-binary','changed-revision','dirty-source','changed-during-build')][string]$Case)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$fixture = Join-Path $root "tmp/release-guard-$Case"
$null = New-Item -ItemType Directory -Path $fixture -Force
$artifact = Join-Path $fixture 'compiled.exe'
$destination = Join-Path $fixture 'launch.exe'
$guard = Join-Path $root 'tools/release.ps1'
$global:releaseGuardRevision = 'final-source'
$global:releaseGuardRevisionReads = 0
$global:releaseGuardCargoCalls = 0
[IO.File]::WriteAllText($artifact, 'new-release-fixture')
[IO.File]::WriteAllText($destination, 'old-release-fixture')
if (Test-Path -LiteralPath "$destination.build.json") { Remove-Item -LiteralPath "$destination.build.json" }

function git {
    $global:LASTEXITCODE = 0
    if ($args -contains 'rev-parse') {
        $global:releaseGuardRevisionReads++
        if ($Case -eq 'changed-during-build' -and $global:releaseGuardRevisionReads -gt 1) { return 'different-source' }
        return $global:releaseGuardRevision
    }
    if ($args -contains 'status' -and $Case -eq 'dirty-source') { return ' M crates/game/src/main.rs' }
}

function cargo {
    $global:releaseGuardCargoCalls++
    if ($args -notcontains '--release' -or $args -notcontains '--locked') { throw 'Expected a locked release build.' }
    if ($Case -eq 'failed-build') { $global:LASTEXITCODE = 1; return }
    @{reason='compiler-artifact';target=@{name='beaver_colony'};profile=@{debug_assertions=$false;test=$false};executable=$artifact} | ConvertTo-Json -Compress
    $global:LASTEXITCODE = 0
}

function Get-Process { return @() }

function Expect-Failure([scriptblock]$Action) {
    $caught = $false
    try { & $Action | Out-Null } catch { $caught = $true }
    if (-not $caught) { throw 'Expected the completion guard to reject this release.' }
}

if ($Case -in @('failed-build','dirty-source','changed-during-build')) {
    Expect-Failure { & $guard -Executable $destination }
    if ([IO.File]::ReadAllText($destination) -ne 'old-release-fixture') { throw 'An unverified build replaced the playable release.' }
    if (Test-Path -LiteralPath "$destination.build.json") { throw 'An unverified release received a completion record.' }
    if ($Case -eq 'dirty-source' -and $global:releaseGuardCargoCalls -ne 0) { throw 'Dirty source was built.' }
} elseif ($Case -eq 'missing-record') {
    Expect-Failure { & $guard -Executable $destination -VerifyOnly }
    if ($global:releaseGuardCargoCalls -ne 0) { throw 'Verification unexpectedly built the game.' }
} else {
    & $guard -Executable $destination | Out-Null
    if ([IO.File]::ReadAllText($destination) -ne 'new-release-fixture') { throw 'The launch path was not updated.' }
    if ($Case -eq 'changed-binary') { [IO.File]::WriteAllText($destination, 'stale-release') }
    if ($Case -eq 'changed-revision') { $global:releaseGuardRevision = 'newer-source' }
    if ($Case -eq 'success') { & $guard -Executable $destination -VerifyOnly | Out-Null }
    else { Expect-Failure { & $guard -Executable $destination -VerifyOnly } }
    if ($global:releaseGuardCargoCalls -ne 1) { throw 'Verification unexpectedly built the game.' }
}
Write-Output "PASS $Case (mock build only)"
