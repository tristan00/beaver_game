param(
    [Parameter(Mandatory = $true)][string]$Executable,
    [switch]$VerifyOnly
)

$ErrorActionPreference = 'Stop'
$sourceRoot = Split-Path -Parent $PSScriptRoot
if (-not [IO.Path]::IsPathRooted($Executable)) { throw 'Executable must be the absolute path the user launches.' }
$destination = [IO.Path]::GetFullPath($Executable)
$recordPath = "$destination.build.json"

function Get-SourceRevision {
    $revision = & git -C $sourceRoot rev-parse HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Cannot identify the source revision.' }
    $changes = & git -C $sourceRoot status --porcelain --untracked-files=all
    if ($LASTEXITCODE -ne 0 -or $changes) { throw 'Commit the final source changes before building or verifying the release.' }
    return "$revision".Trim()
}

function Confirm-Release([string]$Revision) {
    if (-not (Test-Path -LiteralPath $recordPath -PathType Leaf)) { throw 'No verified release record exists. Release delivery is pending.' }
    $record = Get-Content -LiteralPath $recordPath -Raw | ConvertFrom-Json
    if ($record.profile -ne 'release' -or $record.commit -ne $Revision -or $record.executable -ne $destination) {
        throw 'The release record does not match the final source and launch path.'
    }
    if ($record.behavior_tests -ne 'passed') { throw 'This release has no passing behavior-test record.' }
    if (-not (Test-Path -LiteralPath $destination -PathType Leaf)) { throw 'The launch executable is missing.' }
    $hash = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash
    if ($hash -ne $record.sha256) { throw 'The launch executable does not match the verified release build.' }
    Write-Output "Verified release: $destination"
    Write-Output "Source commit: $Revision"
    Write-Output "SHA256: $hash"
}

$revision = Get-SourceRevision
if ($VerifyOnly) {
    Confirm-Release $revision
    return
}

$built = $null
Push-Location $sourceRoot
try {
    & python tools/check.py
    if ($LASTEXITCODE -ne 0) { throw 'Behavior tests failed. The existing launch executable was not replaced.' }
    & cargo build --release --locked -p game --bin beaver_colony --message-format=json-render-diagnostics | ForEach-Object {
        $message = $_ | ConvertFrom-Json
        if ($message.reason -eq 'compiler-artifact' -and $message.target.name -eq 'beaver_colony' -and $message.executable) {
            if ($message.profile.debug_assertions -or $message.profile.test) { throw 'Cargo returned a non-release artifact.' }
            $built = [IO.Path]::GetFullPath($message.executable)
        }
    }
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed. The existing launch executable was not replaced.' }
} finally {
    Pop-Location
}
if (-not $built -or -not (Test-Path -LiteralPath $built -PathType Leaf)) { throw 'Cargo did not return a release executable.' }
if ((Get-SourceRevision) -ne $revision) { throw 'Source changed during the build. Release delivery is pending.' }
$hash = (Get-FileHash -LiteralPath $built -Algorithm SHA256).Hash
$running = Get-Process -Name beaver_colony -ErrorAction SilentlyContinue | Where-Object { -not $_.Path -or $_.Path -eq $destination }
if ($running) { throw 'The game is running. Preserve the session and finish release delivery after it is closed.' }
if ($built -ne $destination) {
    $null = New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force
    Copy-Item -LiteralPath $built -Destination $destination -Force
}
if ((Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash -ne $hash) { throw 'Release delivery hash verification failed.' }
@{
    profile = 'release'
    commit = $revision
    source = $sourceRoot
    executable = $destination
    sha256 = $hash
    behavior_tests = 'passed'
    built_utc = [DateTime]::UtcNow.ToString('o')
} | ConvertTo-Json | Set-Content -LiteralPath $recordPath -Encoding UTF8
Confirm-Release $revision
Write-Output 'Release artifact verified. Check the changed behavior in this exact executable before reporting the game ready.'
