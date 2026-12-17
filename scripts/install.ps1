# Installs the rustymem binary on Windows x86_64 from the latest GitHub release.
$ErrorActionPreference = 'Stop'

$Repo = 'joelnicolastorello/rustymem-db'
$BaseUrl = "https://github.com/$Repo/releases/latest/download"
$Target = 'x86_64-pc-windows-msvc'
$Asset = "rustymem-$Target.zip"
$InstallDir = if ($env:RUSTYMEM_INSTALL_DIR) { $env:RUSTYMEM_INSTALL_DIR } else { Join-Path $env:USERPROFILE '.local\bin' }
$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("rustymem-" + [System.Guid]::NewGuid().ToString('N'))

# Installs the release zip; returns the path, $null when no release is available, and throws when it is broken.
function Install-Release {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $ProgressPreference = 'SilentlyContinue'
    Write-Host "Downloading $Asset."
    $zip = Join-Path $TmpDir $Asset
    try {
        Invoke-WebRequest -Uri "$BaseUrl/$Asset" -OutFile $zip -UseBasicParsing
        Invoke-WebRequest -Uri "$BaseUrl/$Asset.sha256" -OutFile "$zip.sha256" -UseBasicParsing
    }
    catch {
        Write-Warning "Could not download the release: $($_.Exception.Message)"
        Write-Warning 'No release may be published yet.'
        return $null
    }

    Write-Host 'Verifying the checksum.'
    $expected = ((Get-Content -Raw "$zip.sha256").Trim() -split '\s+')[0].ToLowerInvariant()
    $actual = (Get-FileHash -Algorithm SHA256 -Path $zip).Hash.ToLowerInvariant()
    if (-not $expected) {
        throw 'The checksum file is empty. The release is broken; not installing.'
    }
    if ($expected -ne $actual) {
        throw "Checksum mismatch. Expected $expected, got $actual. The release may be tampered with; not installing."
    }
    Write-Host 'Checksum is correct.'

    $extract = Join-Path $TmpDir 'extract'
    try {
        Expand-Archive -Path $zip -DestinationPath $extract -Force
    }
    catch {
        throw "Could not extract the archive: $($_.Exception.Message). The release is broken; not installing."
    }
    $exe = Join-Path $extract 'rustymem.exe'
    if (-not (Test-Path $exe)) {
        throw 'The archive does not contain rustymem.exe. The release is broken; not installing.'
    }
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $dest = Join-Path $InstallDir 'rustymem.exe'
    Copy-Item -Path $exe -Destination $dest -Force
    return $dest
}

# Builds and installs from source with cargo; returns the path or $null.
function Install-WithCargo {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Warning 'Cargo was not found, so the source fallback is not possible.'
        Write-Warning 'Install Rust from https://rustup.rs and run this script again, or wait for a published release.'
        Write-Warning "Manual command: cargo install --locked --git https://github.com/$Repo rustymem-db"
        return $null
    }
    Write-Host 'Falling back to cargo install from source. This can take several minutes.'
    & cargo install --locked --git "https://github.com/$Repo" rustymem-db
    if ($LASTEXITCODE -ne 0) {
        Write-Warning 'cargo install failed.'
        return $null
    }
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $script:InstallDir = Join-Path $cargoHome 'bin'
    return (Join-Path $script:InstallDir 'rustymem.exe')
}

# Adds the install directory to the user PATH when it is missing.
function Add-ToUserPath {
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $entries = @()
    if ($userPath) { $entries = $userPath -split ';' | Where-Object { $_ } }
    if ($entries -contains $InstallDir) { return }
    $newPath = (@($entries) + $InstallDir) -join ';'
    [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
    $env:Path = "$env:Path;$InstallDir"
    Write-Output "Added $InstallDir to your user PATH. Open a new terminal to use it."
}

# Runs the installer end to end.
function Main {
    New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null
    try {
        $installed = Install-Release
        if (-not $installed) {
            Write-Output 'No release is available.'
            $installed = Install-WithCargo
        }
        if (-not $installed) { exit 1 }

        Write-Output "Installed rustymem at $installed."
        Add-ToUserPath
        Write-Output 'Next steps.'
        Write-Output 'Step 1: claude plugin marketplace add joelnicolastorello/rustymem-db'
        Write-Output 'Step 2: claude plugin install rustymem-db@rustymem-db'
    }
    catch {
        [Console]::Error.WriteLine("Error: $($_.Exception.Message)")
        exit 1
    }
    finally {
        if (Test-Path $TmpDir) { Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue }
    }
}

Main
