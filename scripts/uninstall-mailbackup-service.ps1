#Requires -RunAsAdministrator
param(
    [string] $ServiceName = 'MailBackupService'
)

$ErrorActionPreference = 'Stop'

& sc.exe query $ServiceName *> $null
if ($LASTEXITCODE -ne 0) {
    Write-Host "Service '$ServiceName' is not installed."
    exit 0
}

& sc.exe stop $ServiceName | Out-Null
Start-Sleep -Seconds 3
& sc.exe delete $ServiceName
if ($LASTEXITCODE -ne 0) {
    throw "Could not delete service '$ServiceName'."
}
Write-Host "Service '$ServiceName' removed. Data and archives were left in place."
