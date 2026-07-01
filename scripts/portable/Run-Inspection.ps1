[CmdletBinding()]
param(
    [Parameter(Mandatory = $false)]
    [string]$GamePath,

    [Parameter(Mandatory = $false)]
    [string]$SavePath,

    [Parameter(Mandatory = $false)]
    [string]$SampleSave
)

$ErrorActionPreference = "Stop"

$PortableRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$Inspector = Join-Path $PortableRoot "soulash-inspect.exe"
$ReportDirectory = Join-Path $PortableRoot "reports"

if (-not (Test-Path -LiteralPath $Inspector -PathType Leaf)) {
    throw "No se encontró soulash-inspect.exe junto al script."
}

New-Item -ItemType Directory -Force -Path $ReportDirectory | Out-Null

function Invoke-InspectorJson {
    param(
        [Parameter(Mandatory = $true)]
        [string[]]$Arguments
    )

    $Output = & $Inspector @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "soulash-inspect terminó con código $LASTEXITCODE."
    }
    return ($Output | Out-String | ConvertFrom-Json)
}

function Invoke-InspectorReport {
    param(
        [Parameter(Mandatory = $true)]
        [string[]]$Arguments,

        [Parameter(Mandatory = $true)]
        [string]$OutputName
    )

    & $Inspector @Arguments --json --anonymize --output (Join-Path $ReportDirectory $OutputName)
    if ($LASTEXITCODE -ne 0) {
        throw "No se pudo generar $OutputName."
    }
}

Write-Host "Soulash 2 Companion - inspección portable de Fase 0"
Write-Host "No se modificará la instalación ni la partida."

if (-not $GamePath) {
    Write-Host "Detectando instalación..."
    $Installation = Invoke-InspectorJson -Arguments @("discover-installation", "--json")
    $PreferredInstallation = $Installation.candidates |
        Where-Object { $_.validation -eq "compatible_candidate" } |
        Select-Object -First 1
    if (-not $PreferredInstallation) {
        $PreferredInstallation = $Installation.candidates | Select-Object -First 1
    }
    if ($PreferredInstallation) {
        $GamePath = $PreferredInstallation.path
    }
}

if (-not $GamePath -or -not (Test-Path -LiteralPath $GamePath -PathType Container)) {
    throw "No se pudo detectar GamePath. Ejecuta de nuevo con -GamePath `"C:\ruta\Soulash 2`"."
}

if (-not $SavePath) {
    Write-Host "Detectando carpeta de saves..."
    $Roots = Invoke-InspectorJson -Arguments @("discover-save-roots", "--json")
    $PreferredRoot = $Roots.candidates |
        Where-Object { $_.matched_name -ieq "saves" } |
        Select-Object -First 1
    if (-not $PreferredRoot) {
        $PreferredRoot = $Roots.candidates | Select-Object -First 1
    }
    if ($PreferredRoot) {
        $SavePath = $PreferredRoot.path
    }
}

if (-not $SavePath -or -not (Test-Path -LiteralPath $SavePath -PathType Container)) {
    throw "No se pudo detectar SavePath. Ejecuta de nuevo con -SavePath `"C:\ruta\saves`"."
}

if (-not $SampleSave) {
    Write-Host "Seleccionando la partida candidata más reciente..."
    $Saves = Invoke-InspectorJson -Arguments @("list-saves", "--save-path", $SavePath, "--json")
    $PreferredSave = $Saves.candidates |
        Sort-Object -Property modified_unix_seconds -Descending |
        Select-Object -First 1
    if ($PreferredSave) {
        $SampleSave = $PreferredSave.path
    }
}

if (-not $SampleSave -or -not (Test-Path -LiteralPath $SampleSave)) {
    throw "No se pudo seleccionar una partida candidata."
}

$Metadata = [ordered]@{
    inspected_at_utc = [DateTime]::UtcNow.ToString("o")
    operating_system = [System.Environment]::OSVersion.VersionString
    architecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
    tool_version = (& $Inspector --version).Trim()
    game_version = "unknown_pending_report_analysis"
}
$Metadata |
    ConvertTo-Json -Depth 4 |
    Set-Content -LiteralPath (Join-Path $ReportDirectory "inspection-metadata.json") -Encoding UTF8

Write-Host "Generando informes anonimizados..."
Invoke-InspectorReport -OutputName "installation-auto.json" -Arguments @(
    "discover-installation"
)
Invoke-InspectorReport -OutputName "installation-manual.json" -Arguments @(
    "discover-installation", "--path", $GamePath
)
Invoke-InspectorReport -OutputName "save-roots-auto.json" -Arguments @(
    "discover-save-roots"
)
Invoke-InspectorReport -OutputName "mods.json" -Arguments @(
    "list-mods", "--game-path", $GamePath
)
Invoke-InspectorReport -OutputName "core.json" -Arguments @(
    "inspect-core", "--game-path", $GamePath
)
Invoke-InspectorReport -OutputName "saves.json" -Arguments @(
    "list-saves", "--save-path", $SavePath
)
Invoke-InspectorReport -OutputName "save-inspection.json" -Arguments @(
    "inspect-save", $SampleSave,
    "--stability-observations", "3",
    "--stability-interval-ms", "750",
    "--snapshot-attempts", "3"
)
Invoke-InspectorReport -OutputName "known-npc-candidates.json" -Arguments @(
    "find-known-npcs", $SampleSave,
    "--stability-observations", "3",
    "--stability-interval-ms", "750",
    "--snapshot-attempts", "3"
)

Write-Host ""
Write-Host "Inspección terminada."
Write-Host "Informes: $ReportDirectory"
Write-Host "No compartas saves originales."

