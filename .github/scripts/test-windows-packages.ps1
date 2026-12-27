# Tests the Windows packages of release.yml: unpacks the zip, then installs Floret
# for this user, adds the command line, moves notes and uninstalls it all again.
#
# Meant for GitHub's throwaway machines. It changes the PATH of whoever runs it and
# deletes notes, and stops if Floret is installed or has been used already.
param(
    [Parameter(Mandatory)] [string] $Folder,
    [Parameter(Mandatory)] [string] $Version
)

$ErrorActionPreference = 'Stop'
# Not TEMP: a Floret there does not keep its notes with it, because it may have been
# started from inside an archive.
$parent = $env:RUNNER_TEMP ? $env:RUNNER_TEMP : $HOME
$root = Join-Path $parent "floret-package-test-$PID"
$app = Join-Path $root 'installed'
$log = Join-Path $root 'setup.log'
# Where Floret 1.0 had settings and notes, and where they are now.
$profileData = Join-Path $env:APPDATA 'floret'
$ownData = Join-Path $app 'data'

function Assert-Version([string] $Dir) {
    foreach ($name in 'floret', 'floret-cli') {
        # The pipe also makes PowerShell wait for floret.exe, a GUI program.
        $actual = (& (Join-Path $Dir "$name.exe") --version | Out-String).Trim()
        if ($actual -ne "$name $Version") {
            throw "$Dir\$name.exe says '$actual' instead of '$name $Version'"
        }
    }
}

function Test-UserPath {
    $entries = [Environment]::GetEnvironmentVariable('Path', 'User') -split ';'
    @($entries | Where-Object { $_.TrimEnd('\') -eq $app }).Count -gt 0
}

function Get-UninstallEntry {
    Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction Ignore |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -like 'Floret*' }
}

# Start-Process waits for the program and everything it starts. That matters for
# the uninstaller, which continues in a copy of itself.
function Invoke-Quietly([string] $Program, [string[]] $Options) {
    $all = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$log`"") + $Options
    $process = Start-Process -FilePath $Program -ArgumentList $all -Wait -PassThru
    if ($process.ExitCode -ne 0) {
        Get-Content $log -ErrorAction Ignore | Write-Host
        throw "$Program ended with exit code $($process.ExitCode)"
    }
}

function Invoke-Cli([string] $Dir, [string[]] $Options) {
    $output = & (Join-Path $Dir 'floret-cli.exe') --json @Options
    if ($LASTEXITCODE -ne 0) { throw "floret-cli $Options ended with exit code $LASTEXITCODE" }
    $output | ConvertFrom-Json
}

function Assert-Notes([string] $Dir, [string] $Place, [int] $Count) {
    $status = Invoke-Cli $Dir 'setup', 'data', 'status'
    if ($status.data_dir -ne $Place -or $status.note_count -ne $Count) {
        throw "$Dir has $($status.note_count) notes in $($status.data_dir), not $Count in $Place"
    }
}

function Uninstall-Floret([string[]] $Options = @()) {
    Invoke-Quietly (Join-Path $app 'unins000.exe') $Options
    # The last step, deleting the uninstaller, may come a moment later.
    for ($i = 0; (Test-Path (Join-Path $app 'unins000.exe')) -and $i -lt 30; $i++) { Start-Sleep 1 }
    if (Get-UninstallEntry) { throw 'Windows still lists Floret as installed' }
}

function Assert-Gone([string] $Path) {
    for ($i = 0; (Test-Path $Path) -and $i -lt 10; $i++) { Start-Sleep 1 }
    if (Test-Path $Path) { throw "Left behind: $(Get-ChildItem $Path -Recurse -Force -Name)" }
}

if (Get-UninstallEntry) {
    throw 'Floret is installed here already, and this test would remove it'
}
if (Test-Path $profileData) {
    throw "Somebody has used Floret here, and this test would delete what is in $profileData"
}
New-Item -ItemType Directory $root | Out-Null

$portable = Join-Path $root 'portable'
Expand-Archive (Join-Path $Folder "floret-$Version-windows-x64.zip") $portable
$files = 'LICENSE.txt', 'NOTICE.txt', 'THIRD-PARTY-LICENSES.txt', 'floret-cli.exe', 'floret.exe'
$difference = Compare-Object $files @(Get-ChildItem $portable -Recurse -Name)
if ($difference) { throw "The zip has other files than expected: $($difference | Out-String)" }
Assert-Version $portable
Invoke-Cli $portable 'note', 'create', '--body', 'Portable' | Out-Null
Assert-Notes $portable (Join-Path $portable 'data') 1
Write-Host 'The zip is fine'

$setup = Join-Path $Folder "floret-$Version-windows-x64-setup.exe"
Invoke-Quietly $setup "/DIR=`"$app`""
Assert-Version $app
if (-not (Get-UninstallEntry)) { throw 'Windows does not list Floret as installed' }
if (Test-UserPath) { throw 'Setup changed the PATH without being asked' }
Invoke-Cli $app 'note', 'create', '--body', 'Hello' | Out-Null
Assert-Notes $app $ownData 1
if (Test-Path $profileData) { throw "Something is in $profileData" }
Write-Host 'Setup is fine'

Invoke-Quietly $setup "/DIR=`"$app`"", '/TASKS=cli'
Assert-Version $app
if (-not (Test-UserPath)) { throw 'The task "cli" did not add Floret to the PATH' }
Assert-Notes $app $ownData 1
Write-Host 'Setup with the command line is fine'

Uninstall-Floret
$left = @(Get-ChildItem $app -Name)
if ("$left" -ne 'data') { throw "Left behind: $left" }
if (Test-UserPath) { throw 'Floret is still on the PATH' }
Write-Host 'Uninstalling is fine'

Invoke-Quietly $setup "/DIR=`"$app`""
Assert-Notes $app $ownData 1
Uninstall-Floret '/DELETEDATA'
Assert-Gone $app
Write-Host 'Uninstalling with all notes is fine'

# Notes of Floret 1.0 stay where they are until somebody wants them moved.
Invoke-Cli $portable '--data-dir', $profileData, 'note', 'create', '--body', 'Old' | Out-Null
Invoke-Quietly $setup "/DIR=`"$app`""
Assert-Notes $app $profileData 1
Invoke-Quietly $setup "/DIR=`"$app`"", '/TASKS=movedata'
Assert-Notes $app $ownData 1
Assert-Gone (Join-Path $profileData 'notes')
Uninstall-Floret '/DELETEDATA'
Assert-Gone $app
Assert-Gone $profileData
Write-Host 'Moving old notes is fine'

Remove-Item $root -Recurse -Force
