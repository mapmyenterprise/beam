<#
.SYNOPSIS
    Runs a jArchi script headlessly via the Archi command-line application and
    captures all console output so an agent can read the result.

.DESCRIPTION
    Wraps:
        Archi.exe -application com.archimatetool.commandline.app -consoleLog -nosplash
                  [--loadModel <model>] --script.runScript <script>

    Archi.exe is a GUI-subsystem binary, so stdout does NOT attach to the parent
    console reliably. We therefore launch via Start-Process -Wait and redirect
    stdout/stderr to temp files, then print them. Exit code is propagated.

.PARAMETER Script
    Path to the .ajs / .js jArchi script to run. Required.

.PARAMETER Model
    Optional .archimate model loaded before the script runs (script sees `model`).

.PARAMETER TimeoutSec
    Kill the Archi process after this many seconds (default 120). Guards against
    GUI dialogs (window.prompt/alert) that would block forever headless.

.PARAMETER ArchiExe
    Override Archi.exe path. Defaults to value in tools/archi-config.json.

.EXAMPLE
    .\run-jarchi.ps1 -Script ..\scripts\foo.ajs -Model ..\tests\models\sandbox.archimate
#>
param(
    [Parameter(Mandatory = $true)] [string]$Script,
    [string]$Model,
    [int]$TimeoutSec = 120,
    [string]$ArchiExe
)

$ErrorActionPreference = 'Stop'

# Emit UTF-8 so German umlauts in script output survive (console + captured pipe).
try {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    $OutputEncoding = [System.Text.Encoding]::UTF8
} catch {}

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$cfgPath = Join-Path $here 'archi-config.json'

if (-not $ArchiExe) {
    if (Test-Path $cfgPath) {
        $cfg = Get-Content $cfgPath -Raw | ConvertFrom-Json
        $ArchiExe = $cfg.archiExe
    }
    if (-not $ArchiExe) { throw "No Archi.exe path given and none in archi-config.json" }
}
if (-not (Test-Path $ArchiExe)) { throw "Archi.exe not found: $ArchiExe" }
if (-not (Test-Path $Script))   { throw "Script not found: $Script" }
$Script = (Resolve-Path $Script).Path
if ($Model) {
    if (-not (Test-Path $Model)) { throw "Model not found: $Model" }
    $Model = (Resolve-Path $Model).Path
}

$cliApp = if ($cfg) { $cfg.cliApplication } else { 'com.archimatetool.commandline.app' }

$outFile = [System.IO.Path]::GetTempFileName()
$errFile = [System.IO.Path]::GetTempFileName()

# IMPORTANT: PowerShell 5.1 Start-Process does NOT quote array elements that contain
# spaces. Paths with spaces (e.g. "Proton Drive") then get split and Archi's Eclipse
# CLI parser truncates them ("Could not load model: C:\Users\Peter"). Therefore we build
# ONE argument string with explicit quotes around each path.
function Quote([string]$s) { return '"' + $s + '"' }

$argString = '-application ' + $cliApp + ' -consoleLog -nosplash'
if ($Model) { $argString += ' --loadModel ' + (Quote $Model) }
$argString += ' --script.runScript ' + (Quote $Script)

Write-Host "=== jArchi headless run ===" -ForegroundColor Cyan
Write-Host "Archi : $ArchiExe"
Write-Host "Model : $(if ($Model) { $Model } else { '(none)' })"
Write-Host "Script: $Script"
Write-Host "Args  : $argString"
Write-Host "==========================="

# One headless Archi at a time on this machine: Archi locks its workspace, so a second run
# (another checkout or agent working in parallel) would fail. Wait for the others.
$mutex = New-Object System.Threading.Mutex($false, 'Global\BeamArchiHeadless')
try {
    if (-not $mutex.WaitOne(0)) {
        Write-Host "[run-jarchi] another Archi run is active, waiting ..." -ForegroundColor Yellow
        if (-not $mutex.WaitOne(($TimeoutSec + 600) * 1000)) { throw "Timed out waiting for another Archi run to finish" }
    }
} catch [System.Threading.AbandonedMutexException] {
    # The previous holder died; the mutex is ours now.
}

try {
    $proc = Start-Process -FilePath $ArchiExe -ArgumentList $argString `
        -RedirectStandardOutput $outFile -RedirectStandardError $errFile `
        -PassThru -NoNewWindow

    if (-not $proc.WaitForExit($TimeoutSec * 1000)) {
        try { $proc.Kill() } catch {}
        Write-Host "`n[run-jarchi] TIMEOUT after ${TimeoutSec}s - process killed." -ForegroundColor Red
        Write-Host "  Likely a blocking GUI call (window.prompt/alert/file picker) in the script." -ForegroundColor Yellow
    }
} finally {
    $mutex.ReleaseMutex()
    $mutex.Dispose()
}

# jArchi's CLI console output is written in the system ANSI codepage (Windows-1252),
# NOT UTF-8 (one replacement char per umlaut proved this). Read as Default to decode it
# correctly; [Console]::OutputEncoding=UTF8 (set above) then re-emits proper UTF-8.
$stdout = Get-Content $outFile -Raw -Encoding Default -ErrorAction SilentlyContinue
$stderr = Get-Content $errFile -Raw -Encoding Default -ErrorAction SilentlyContinue
Remove-Item $outFile, $errFile -ErrorAction SilentlyContinue

if ($stdout) { Write-Host "`n----- STDOUT -----"; Write-Host $stdout }
if ($stderr) { Write-Host "`n----- STDERR -----" -ForegroundColor Yellow; Write-Host $stderr }

# Archi's Eclipse launcher often returns a null ExitCode even on success -> treat as 0.
$code = 1
if ($proc.HasExited) {
    $code = $proc.ExitCode
    if ($null -eq $code) { $code = 0 }
}

# Surface script failures that Archi reports via stderr even with exit code 0.
if ($stderr -and ($stderr -match 'Exception|Error:|Could not')) {
    Write-Host "`n[run-jarchi] stderr indicates a problem - check output above." -ForegroundColor Yellow
}

Write-Host "`n[run-jarchi] exit code: $code"
exit $code
