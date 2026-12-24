# Instalador de Wrench para Windows (PowerShell 5.1+).
# Descarga el binario del release oficial, lo instala en
# %LOCALAPPDATA%\Programs\wrench (o -InstallDir), lo agrega al PATH del
# usuario y verifica que `wrench` quede funcional.
#
# Uso:
#   powershell -NoProfile -ExecutionPolicy Bypass -File installers\install.ps1
#   installers\install.ps1 -Version v0.1.0 -InstallDir C:\tools\wrench
#   $env:WRENCH_LOCAL_BIN = "C:\ruta\wrench.exe"; .\installers\install.ps1

[CmdletBinding()]
param(
    [string]$Version = $(if ($env:WRENCH_VERSION) { $env:WRENCH_VERSION } else { "latest" }),
    [string]$InstallDir = $(if ($env:WRENCH_INSTALL_DIR) { $env:WRENCH_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\wrench" }),
    [string]$LocalBin = $env:WRENCH_LOCAL_BIN
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
} catch { }

$Repo = "Lott-Campuzano/wrench"
$Asset = "wrench-windows-x86_64.zip"

function Write-Step([string]$Message) {
    Write-Host "[wrench-installer] $Message"
}

function Fail([string]$Message) {
    [Console]::Error.WriteLine("[wrench-installer] ERROR: $Message")
    exit 1
}

function Get-RemoteFile([string]$Url, [string]$Destination) {
    Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $Destination -TimeoutSec 120
}

function Test-Checksum([string]$FilePath, [string]$SumsFile) {
    if (-not (Test-Path -LiteralPath $SumsFile)) { return }
    $pattern = "[ *]" + [regex]::Escape($Asset) + "$"
    $line = Get-Content -LiteralPath $SumsFile |
        Where-Object { $_ -match $pattern } |
        Select-Object -First 1
    if (-not $line) {
        Write-Step "Aviso: el release no incluye checksum para $Asset; se omite la verificacion."
        return
    }
    $expected = (($line -split "\s+")[0]).ToLowerInvariant()
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $FilePath).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        Fail "Checksum SHA-256 invalido para $Asset (esperado $expected, obtenido $actual)."
    }
    Write-Step "Checksum SHA-256 verificado."
}

function Ensure-UserPath([string]$Directory) {
    $full = [IO.Path]::GetFullPath($Directory).TrimEnd('\')
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    $parts = @()
    if ($current) {
        $parts = $current -split ';' | Where-Object { $_ -and $_.Trim() -ne "" }
    }
    $already = $false
    foreach ($p in $parts) {
        $expanded = $p.Trim().TrimEnd('\')
        if ($expanded -ieq $full) { $already = $true; break }
    }
    if (-not $already) {
        $newPath = if ($current -and $current.Trim() -ne "") { $current.TrimEnd(';') + ";" + $full } else { $full }
        [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
        Write-Step "PATH de usuario actualizado con $full"
    } else {
        Write-Step "El PATH de usuario ya contiene $full"
    }
    # Tambien disponible en esta sesion de PowerShell.
    $env:Path = $full + ";" + $env:Path
}

function Install-Binary([string]$SourceExe, [string]$DestinationExe) {
    $dir = Split-Path -Parent $DestinationExe
    if (-not (Test-Path -LiteralPath $dir)) {
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
    }
    $tmp = Join-Path $dir (".wrench.tmp." + [guid]::NewGuid().ToString("N") + ".exe")
    Copy-Item -LiteralPath $SourceExe -Destination $tmp -Force
    Move-Item -LiteralPath $tmp -Destination $DestinationExe -Force
}

$tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("wrench-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null

try {
    $destExe = Join-Path $InstallDir "wrench.exe"

    if ($LocalBin -and (Test-Path -LiteralPath $LocalBin -PathType Leaf)) {
        Write-Step "Usando binario local: $LocalBin"
        Install-Binary -SourceExe $LocalBin -DestinationExe $destExe
    } else {
        if ($Version -and $Version -ne "latest") {
            $tag = $Version
            if (-not $tag.StartsWith("v")) { $tag = "v$tag" }
            $baseUrl = "https://github.com/$Repo/releases/download/$tag"
        } else {
            $baseUrl = "https://github.com/$Repo/releases/latest/download"
        }
        $zipPath = Join-Path $tmpDir $Asset
        $sumsPath = Join-Path $tmpDir "SHA256SUMS"
        Write-Step "Descargando $Asset ($Version)..."
        try {
            Get-RemoteFile -Url "$baseUrl/$Asset" -Destination $zipPath
        } catch {
            Fail "No se pudo descargar $baseUrl/$Asset. Verifica la version y tu conexion. Detalle: $($_.Exception.Message)"
        }
        $haveSums = $false
        try {
            Get-RemoteFile -Url "$baseUrl/SHA256SUMS" -Destination $sumsPath
            $haveSums = $true
        } catch {
            Write-Step "Aviso: el release no publica SHA256SUMS; se omite la verificacion."
        }
        if ($haveSums) {
            Test-Checksum -FilePath $zipPath -SumsFile $sumsPath
        }

        $extractDir = Join-Path $tmpDir "extract"
        Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
        $exe = Get-ChildItem -LiteralPath $extractDir -Recurse -Filter "wrench.exe" -File |
            Select-Object -First 1
        if (-not $exe) {
            Fail "El archivo $Asset no contiene wrench.exe."
        }
        Install-Binary -SourceExe $exe.FullName -DestinationExe $destExe
    }

    Write-Step "Binario instalado en $destExe"
    Ensure-UserPath -Directory $InstallDir

    # Verificacion funcional con el binario instalado.
    $versionOut = & $destExe --version 2>&1
    if ($LASTEXITCODE -ne 0) {
        Fail "El binario instalado no pudo ejecutarse: $versionOut"
    }
    $listOut = & $destExe list --json 2>&1
    if ($LASTEXITCODE -ne 0) {
        Fail "El binario instalado no pudo cargar el registry embebido: $listOut"
    }
    Write-Step "Wrench funcional: $versionOut"
    Write-Step "Listo. Abre una terminal nueva (o ejecuta `$env:Path = `"$InstallDir;`$env:Path`") y prueba: wrench doctor"
} catch {
    Fail $_.Exception.Message
} finally {
    if (Test-Path -LiteralPath $tmpDir) {
        Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
