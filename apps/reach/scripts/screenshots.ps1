# Takes screenshots of the real Reach on Windows, with its made-up demo library:
#   scripts\demo\reach-screenshots.ps1 <work-dir> [-Exe <path>]
# Writes apps\reach\assets\screenshots\*.png. Needs a build (cargo build --release -p reach).
# Your own Reach can stay open: a copy with its own config runs beside it.
param(
    [Parameter(Mandatory = $true)][string]$WorkDir,
    [string]$Exe = ""
)
$ErrorActionPreference = "Stop"
. "$PSScriptRoot\..\..\..\scripts\capture.ps1"
$repo = (Resolve-Path "$PSScriptRoot\..\..\..").Path
if (-not $Exe) { $Exe = Join-Path $repo "target\release\reach.exe" }
if (-not (Test-Path $Exe)) { throw "no build at $Exe" }
$outDir = Join-Path $repo "apps\reach\assets\screenshots"
New-Item -ItemType Directory -Force $WorkDir, $outDir | Out-Null
$work = (Resolve-Path $WorkDir).Path

function Click($hwnd, [int]$x, [int]$y) {
    $at = [IntPtr](($y -shl 16) -bor $x)
    foreach ($m in @(@(0x200, 0), @(0x201, 1), @(0x202, 0))) {
        [FamilyShot]::PostMessage($hwnd, $m[0], [IntPtr]$m[1], $at) | Out-Null
        Start-Sleep -Milliseconds 120
    }
    Start-Sleep -Milliseconds 900
}

function Shots([string]$Theme, [scriptblock]$Take) {
    $config = Join-Path $work "config-$($Theme -replace ' ', '-')"
    New-Item -ItemType Directory -Force $config | Out-Null
    Set-Content "$config\settings.toml" "version = 1`ntheme = `"$Theme`"`npane_gap = 6.0`nhotkey = `"ctrl-alt-shift-f11`"`n"
    $env:REACH_CONFIG_DIR = $config
    $env:REACH_DEMO = "1"
    $proc = Start-Process -FilePath $Exe -PassThru
    try {
        Start-Sleep -Seconds 4
        $dock = [FamilyShot]::Find([uint32]$proc.Id, 'Zed::Window')
        $shell = [FamilyShot]::Find([uint32]$proc.Id, 'ReachShell')
        & $Take $proc $dock $shell
    } finally {
        # Asked to close, not killed, so it gives its screen edge back.
        [FamilyShot]::PostMessage($dock, 0x10, [IntPtr]0, [IntPtr]0) | Out-Null
        Start-Sleep -Seconds 2
        Remove-Item Env:REACH_CONFIG_DIR, Env:REACH_DEMO -ErrorAction SilentlyContinue
    }
}

# 0x312 = WM_HOTKEY, to Reach's own window: no key is pressed.
function Toggle($shell) {
    [FamilyShot]::PostMessage($shell, 0x312, [IntPtr]1, [IntPtr]0) | Out-Null
    Start-Sleep -Milliseconds 1500
}

Shots "Reach" {
    param($proc, $dock, $shell)
    Save-AppWindow $proc "$outDir\rail.png"
    Toggle $shell
    Save-AppWindow $proc "$outDir\panel.png"
    Click $dock 252 17
    Click $dock 80 162
    Save-AppWindow $proc "$outDir\settings.png"
}
Shots "Reach Blue" {
    param($proc, $dock, $shell)
    Toggle $shell
    Save-AppWindow $proc "$outDir\panel-blue.png"
}
Shots "Reach Light" {
    param($proc, $dock, $shell)
    Toggle $shell
    Save-AppWindow $proc "$outDir\panel-light.png"
}
