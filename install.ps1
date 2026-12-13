$ErrorActionPreference = "Stop"

$Repo = "PPhantomuser/meridian-lang"
$InstallDir = "$HOME\.meridian\bin"
$LibDir = "$HOME\.meridian\lib"
$BinName = "meridian.exe"
$ExtId = "meridian-lang.meridian-lang"

Write-Host ""
Write-Host "    __  ___           _     ___"
Write-Host "   /  |/  /__________(_)___/ (_)___ _____ "
Write-Host "  / /|_/ / _ \ ___/ / / __  / / __ \`/ __ \"
Write-Host " / /  / /  __/ /  / / / /_/ / / /_/ / / / /"
Write-Host "/_/  /_/\___/_/  /_/_/\__,_/_/\__,_/_/ /_/ "
Write-Host ""
Write-Host "Welcome to the Meridian installer!"
Write-Host ""

Write-Host "[1/4] Detecting Windows architecture..."
$Architecture = $env:PROCESSOR_ARCHITECTURE.ToLower()
if ($Architecture -eq "amd64" -or $Architecture -eq "x86_64") {
    $Arch = "x86_64"
} else {
    Write-Error "Unsupported architecture: $Architecture"
    exit 1
}

$ReleaseFile = "meridian-windows-${Arch}.exe"
$DownloadUrl = "https://github.com/${Repo}/releases/latest/download/${ReleaseFile}"

Write-Host "[2/4] Downloading Meridian CLI and AOT static runtime for Windows ($Arch)..."
if (!(Test-Path -Path $InstallDir)) {
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
}
if (!(Test-Path -Path $LibDir)) {
    New-Item -ItemType Directory -Force -Path $LibDir | Out-Null
}

$DestPath = Join-Path -Path $InstallDir -ChildPath $BinName
try {
    Invoke-WebRequest -Uri $DownloadUrl -OutFile $DestPath
    Write-Host "      Installed CLI: $DestPath"
} catch {
    Write-Error "Error: Failed to download from $DownloadUrl"
    Write-Host "Tip: Download manually from https://github.com/${Repo}/releases/latest"
    exit 1
}

$RuntimeUrl = "https://github.com/${Repo}/releases/latest/download/meridian_runtime-windows-${Arch}.lib"
$RuntimeDest = Join-Path -Path $LibDir -ChildPath "meridian_runtime.lib"
try {
    Invoke-WebRequest -Uri $RuntimeUrl -OutFile $RuntimeDest
    Copy-Item $RuntimeDest (Join-Path -Path $InstallDir -ChildPath "meridian_runtime.lib") -Force
    Write-Host "      Installed AOT runtime: $RuntimeDest"
} catch {
    Write-Host "      Note: Prebuilt AOT staticlib unavailable; fallback C runtime will be used."
}

Write-Host "[3/4] Configuring User PATH..."
$UserPath = [Environment]::GetEnvironmentVariable("PATH", "User")
if ($UserPath -notmatch [regex]::Escape($InstallDir)) {
    $NewPath = "$InstallDir;$UserPath"
    [Environment]::SetEnvironmentVariable("PATH", $NewPath, "User")
    Write-Host "      Added $InstallDir to your User PATH"
} else {
    Write-Host "      PATH already includes $InstallDir"
}

Write-Host "[4/4] Editor integration..."
$CodeCli = Get-Command "code" -ErrorAction SilentlyContinue
if ($CodeCli) {
    $Reply = Read-Host "      Install Meridian syntax & LSP extension for VS Code? [y/N]"
    if ($Reply -match "^[yY]") {
        & code --install-extension $ExtId
    } else {
        Write-Host "      Skipped. Install later via: code --install-extension $ExtId"
    }
} else {
    Write-Host "      Tip: For VS Code / Cursor syntax & LSP support, run:"
    Write-Host "      code --install-extension $ExtId"
}

Write-Host ""
Write-Host "Meridian was successfully installed!"
Write-Host "To get started, please restart your PowerShell terminal."
Write-Host ""
Write-Host "Then verify your installation:"
Write-Host "    meridian --version"
Write-Host "    meridian new hello; cd hello; meridian run src/main.mer"
Write-Host ""
