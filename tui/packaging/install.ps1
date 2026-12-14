[CmdletBinding()]
param(
    [string]$InstallDirectory = (Join-Path ([Environment]::GetFolderPath("LocalApplicationData")) "Programs\Buckyball")
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$sourceDirectory = $PSScriptRoot
$requiredFiles = @(
    "buckyball.exe",
    "buckyball-core.exe",
    "LICENSE",
    "README.txt"
)

foreach ($file in $requiredFiles) {
    $candidate = Join-Path $sourceDirectory $file
    if (-not (Test-Path -LiteralPath $candidate -PathType Leaf)) {
        throw "The package is incomplete: $file is missing."
    }
}

$InstallDirectory = [IO.Path]::GetFullPath($InstallDirectory)
New-Item -ItemType Directory -Force -Path $InstallDirectory | Out-Null

foreach ($file in $requiredFiles) {
    Copy-Item -LiteralPath (Join-Path $sourceDirectory $file) -Destination (Join-Path $InstallDirectory $file) -Force
}

$comparisonDirectory = $InstallDirectory.TrimEnd([char[]]@("\", "/"))
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
$pathEntries = @($userPath -split ";" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
$alreadyOnPath = $false

foreach ($entry in $pathEntries) {
    try {
        $normalizedEntry = [IO.Path]::GetFullPath($entry).TrimEnd([char[]]@("\", "/"))
        if ([string]::Equals($normalizedEntry, $comparisonDirectory, [StringComparison]::OrdinalIgnoreCase)) {
            $alreadyOnPath = $true
            break
        }
    } catch {
        Write-Verbose "Ignoring malformed PATH entry: $entry"
    }
}

if (-not $alreadyOnPath) {
    $updatedPath = if ([string]::IsNullOrWhiteSpace($userPath)) {
        $InstallDirectory
    } else {
        "$userPath;$InstallDirectory"
    }
    [Environment]::SetEnvironmentVariable("Path", $updatedPath, "User")

    try {
        if (-not ("Buckyball.NativeMethods" -as [type])) {
            Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

namespace Buckyball {
    public static class NativeMethods {
        [DllImport("user32.dll", CharSet = CharSet.Auto, SetLastError = true)]
        public static extern IntPtr SendMessageTimeout(
            IntPtr window,
            uint message,
            UIntPtr wParam,
            string lParam,
            uint flags,
            uint timeout,
            out UIntPtr result
        );
    }
}
"@
        }
        $result = [UIntPtr]::Zero
        [Buckyball.NativeMethods]::SendMessageTimeout(
            [IntPtr]0xffff,
            0x001A,
            [UIntPtr]::Zero,
            "Environment",
            2,
            5000,
            [ref]$result
        ) | Out-Null
    } catch {
        Write-Verbose "Windows could not be notified to refresh the PATH immediately."
    }
}

$defaultInstallDirectory = Join-Path ([Environment]::GetFolderPath("LocalApplicationData")) "Programs\Buckyball"
$npmDirectory = Join-Path ([Environment]::GetFolderPath("ApplicationData")) "npm"
$machinePathEntries = @(([Environment]::GetEnvironmentVariable("Path", "Machine") -split ";" | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }))
$npmDirectoryIsPersistent = $false

foreach ($entry in @($pathEntries) + @($machinePathEntries)) {
    try {
        $normalizedEntry = [IO.Path]::GetFullPath($entry).TrimEnd([char[]]@("\", "/"))
        if ([string]::Equals($normalizedEntry, $npmDirectory.TrimEnd([char[]]@("\", "/")), [StringComparison]::OrdinalIgnoreCase)) {
            $npmDirectoryIsPersistent = $true
            break
        }
    } catch {
        Write-Verbose "Ignoring malformed PATH entry: $entry"
    }
}

# Some terminal hosts retain the PATH they had before installation. A forwarding
# shim in an already-persistent command directory makes the installation visible
# to those hosts without asking the user to restart the desktop application.
if (
    $npmDirectoryIsPersistent -and
    (Test-Path -LiteralPath $npmDirectory -PathType Container) -and
    [string]::Equals(
        $InstallDirectory.TrimEnd([char[]]@("\", "/")),
        $defaultInstallDirectory.TrimEnd([char[]]@("\", "/")),
        [StringComparison]::OrdinalIgnoreCase
    )
) {
    $shimPath = Join-Path $npmDirectory "buckyball.cmd"
    $shimContent = @(
        "@echo off"
        '"%LOCALAPPDATA%\Programs\Buckyball\buckyball.exe" %*'
        "exit /b %ERRORLEVEL%"
    ) -join "`r`n"
    [IO.File]::WriteAllText($shimPath, "$shimContent`r`n", [Text.Encoding]::ASCII)
}

Write-Host "Buckyball installed to $InstallDirectory"
Write-Host "Open a new terminal and run: buckyball"
