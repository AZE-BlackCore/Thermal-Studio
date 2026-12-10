param(
    [string]$ProjectPath,
    [string]$SessionId,
    [string]$Out = "examples/lceda_export.json",
    [string]$ThermalMap,
    [string]$IrOut,
    [string]$CopperCoverage,
    [ValidateSet("fd2d", "fd3d")]
    [string]$Solver = "fd2d",
    [switch]$Headless,
    [switch]$Import,
    [switch]$KeepSession
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$ExportScript = Join-Path $PSScriptRoot "export_thermal.js"

function Resolve-RepoPath([string]$Path) {
    if ([System.IO.Path]::IsPathRooted($Path)) { return $Path }
    return (Join-Path $RepoRoot $Path)
}

function Find-Lceda {
    $command = Get-Command "lceda-pro" -ErrorAction SilentlyContinue
    if ($command) { return $command.Source }
    $fallbacks = @(
        "C:\Software\SZJLC\lceda-pro\lceda-pro.exe",
        "C:\Program Files\lceda-pro\lceda-pro.exe"
    )
    foreach ($candidate in $fallbacks) {
        if (Test-Path -LiteralPath $candidate) { return $candidate }
    }
    throw "未找到 lceda-pro。请安装嘉立创 EDA 专业版 V4.1.70+，并把安装目录加入 PATH。"
}

function Invoke-LcedaJson {
    param([string[]]$Arguments)
    $text = (& $exe @Arguments | Out-String).Trim()
    if (-not $text) { throw "lceda-pro 没有返回 JSON：$($Arguments -join ' ')" }
    $payload = $text | ConvertFrom-Json
    if (-not $payload.ok) {
        $message = if ($payload.error -and $payload.error.message) { $payload.error.message } else { "未知错误" }
        throw "lceda-pro 返回 ok=false：$message"
    }
    return @{ Text = $text; Value = $payload.value }
}

$exe = Find-Lceda
$OutPath = Resolve-RepoPath $Out
$OutDir = Split-Path -Parent $OutPath
if ($OutDir -and -not (Test-Path -LiteralPath $OutDir)) {
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
}

$openedSession = $false
try {
    if (-not $SessionId) {
        if ($ProjectPath) {
            $openArgs = @("open", "--path", (Resolve-RepoPath $ProjectPath))
            if ($Headless) { $openArgs += @("--headless", "true") }
            $opened = Invoke-LcedaJson -Arguments $openArgs
            $SessionId = [string]$opened.Value.sessionId
            $openedSession = $true
        }
        else {
            $sessions = Invoke-LcedaJson -Arguments @("session", "list")
            $first = @($sessions.Value) | Where-Object { $_.status -eq "alive" -and $_.path } | Select-Object -First 1
            if (-not $first) {
                throw "没有可用会话。请先打开一个 .eprj3 工程，或传 -ProjectPath <工程路径>。"
            }
            $SessionId = [string]$first.sessionId
        }
    }

    if (-not $SessionId) { throw "未能取得 lceda-pro 会话 ID" }
    Write-Output "session: $SessionId"
    $result = Invoke-LcedaJson -Arguments @(
        "invoke", "--session", $SessionId, "--code-file", $ExportScript, "--timeout", "120000"
    )
    $payload = $result.Text | ConvertFrom-Json
    Set-Content -LiteralPath $OutPath -Value $result.Text -Encoding utf8NoBOM
    Write-Output "export: $OutPath"

    $stepSource = [string]$result.Value.source.step_path
    if ($stepSource -and (Test-Path -LiteralPath $stepSource)) {
        $stepLocal = [System.IO.Path]::ChangeExtension($OutPath, ".step")
        Copy-Item -LiteralPath $stepSource -Destination $stepLocal -Force
        $stepItem = Get-Item -LiteralPath $stepLocal
        $payload.value.source.step_path = $stepLocal
        $payload.value.source.step_size = $stepItem.Length
        $payload.value.source.step_sha256 = (Get-FileHash -LiteralPath $stepLocal -Algorithm SHA256).Hash.ToLowerInvariant()
        Set-Content -LiteralPath $OutPath -Value ($payload | ConvertTo-Json -Depth 100) -Encoding utf8NoBOM
        Write-Output "step: $stepLocal"
    }

    if ($Import) {
        $irPath = if ($IrOut) { Resolve-RepoPath $IrOut } else {
            [System.IO.Path]::ChangeExtension($OutPath, ".ir.json")
        }
        $templatePath = [System.IO.Path]::ChangeExtension($OutPath, ".thermal.csv")
        $importArgs = @("run", "-q", "-p", "tl-cli", "--", "eda-import", $OutPath, "--out", $irPath, "--template", $templatePath, "--solver", $Solver)
        if ($ThermalMap) { $importArgs += @("--thermal-map", (Resolve-RepoPath $ThermalMap)) }
        if ($CopperCoverage) { $importArgs += @("--copper-coverage", $CopperCoverage) }
        $stepPath = [System.IO.Path]::ChangeExtension($OutPath, ".step")
        if (Test-Path -LiteralPath $stepPath) {
            $importArgs += @("--step", $stepPath)
        }
        if ($Solver -eq "fd3d") { $importArgs += @("--max-cells", "1000000") }
        & cargo @importArgs
        if ($LASTEXITCODE -ne 0) { throw "tl-cli eda-import 失败，退出码 $LASTEXITCODE" }
        Write-Output "ir: $irPath"
        Write-Output "template: $templatePath"
    }
}
finally {
    if ($openedSession -and -not $KeepSession -and $SessionId) {
        & $exe session close --session $SessionId --destroy | Out-Null
    }
}
