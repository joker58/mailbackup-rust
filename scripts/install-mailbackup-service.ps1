#Requires -RunAsAdministrator
<#
.SYNOPSIS
Install MailBackup-Rust as a Windows service under a dedicated account.

.EXAMPLE
.\install-mailbackup-service.ps1 `
  -Account '.\MailBackupSvc' `
  -Password 'ChangeMe!' `
  -DataDir 'C:\ProgramData\MailBackup-Rust' `
  -ArchiveDir 'C:\ProgramData\MailBackup-Archive'

If the service account is new, create it first and grant "Log on as a service"
in secpol.msc. The account needs access to DataDir and ArchiveDir.
#>
param(
    [Parameter(Mandatory = $true)]
    [string] $Account,

    [Parameter(Mandatory = $true)]
    [string] $Password,

    [string] $DataDir = 'C:\ProgramData\MailBackup-Rust',
    [string] $ArchiveDir,
    [string] $ServiceExe = (Join-Path $PSScriptRoot '..\target\release\mailbackup-service.exe'),
    [string] $SeedFrom,
    [string] $ServiceName = 'MailBackupService'
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $ServiceExe)) {
    $candidates = @(
        (Join-Path $PSScriptRoot 'mailbackup-service.exe'),
        (Join-Path $PSScriptRoot '..\mailbackup-service.exe'),
        (Join-Path $env:ProgramFiles 'MailBackup-Rust\mailbackup-service.exe')
    )
    $found = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if ($found) { $ServiceExe = (Resolve-Path -LiteralPath $found).Path }
}

if (-not (Test-Path -LiteralPath $ServiceExe)) {
    throw "Service binary not found: $ServiceExe. Build it with: cargo build -p mailbackup-cli --release --bin mailbackup-service"
}

New-Item -ItemType Directory -Path $DataDir -Force | Out-Null

if ($SeedFrom) {
    if (-not (Test-Path -LiteralPath $SeedFrom)) {
        throw "Seed directory not found: $SeedFrom"
    }
    Write-Host "Copying data from $SeedFrom to $DataDir"
    Copy-Item -Path (Join-Path $SeedFrom '*') -Destination $DataDir -Recurse -Force
}

if (-not (Test-Path -LiteralPath (Join-Path $DataDir 'mailbackup.db'))) {
    Write-Warning "No mailbackup.db in $DataDir. Start MailBackup-Rust once with this data directory, or pass -SeedFrom."
}

if ($ArchiveDir) {
    New-Item -ItemType Directory -Path $ArchiveDir -Force | Out-Null
    & icacls.exe $ArchiveDir /grant "${Account}:(OI)(CI)F" /T | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "icacls failed for archive directory $ArchiveDir"
    }
}

& icacls.exe $DataDir /grant "${Account}:(OI)(CI)F" /T | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "icacls failed for data directory $DataDir"
}

# Remove an existing service so this script is idempotent.
& sc.exe query $ServiceName *> $null
if ($LASTEXITCODE -eq 0) {
    & sc.exe stop $ServiceName | Out-Null
    & sc.exe delete $ServiceName | Out-Null
    Start-Sleep -Seconds 2
}

$binPath = "`"$ServiceExe`" --data-dir `"$DataDir`""
& sc.exe create $ServiceName "binPath= $binPath" "obj= $Account" "password= $Password" "start= delayed-auto" "DisplayName= MailBackup-Rust Backup Service"
if ($LASTEXITCODE -ne 0) {
    throw "sc create failed. The account needs the 'Log on as a service' right and a valid password."
}

& sc.exe description $ServiceName "Headless MailBackup-Rust scheduler and backup service" | Out-Null
& sc.exe failure $ServiceName "reset= 86400" "actions= restart/60000/restart/60000/restart/60000" | Out-Null
& reg.exe add "HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\MailBackupService" /v EventMessageFile /t REG_EXPAND_SZ /d "%SystemRoot%\System32\EventCreate.exe" /f | Out-Null
& sc.exe start $ServiceName
if ($LASTEXITCODE -ne 0) {
    throw "Service created but could not start. Check Event Viewer and the account's 'Log on as a service' right."
}

Write-Host "Service '$ServiceName' is installed and running."
Write-Host "Data:    $DataDir"
if ($ArchiveDir) { Write-Host "Archive: $ArchiveDir" }
Write-Host "Logs:    $(Join-Path $DataDir 'logs')"
