# Package explicit files only. Never include the development tree or player data.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cannot read Cargo metadata' }
    $version = $metadata.packages[0].version
    $binary = Join-Path $metadata.target_directory 'x86_64-pc-windows-msvc/release/rmusic.exe'
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) { throw "Missing $binary" }
    if ((& $binary --version | Out-String).Trim() -ne "RMusic $version") { throw 'Build version mismatch' }
    $folder = New-Item -ItemType Directory -Path 'dist/release' -Force
    $payload = (New-Item -ItemType Directory -Path 'dist/package' -Force).FullName
    Copy-Item -LiteralPath $binary -Destination "$payload/rmusic.exe" -Force
    Copy-Item -LiteralPath 'LICENSE' -Destination "$payload/RMusic-License.txt" -Force
    $instructions = (Get-Content 'docs/RMusic-Readme.txt' -Raw -Encoding utf8).Replace('@VERSION@', $version)
    Set-Content -LiteralPath "$payload/RMusic-Readme.txt" -Value $instructions -Encoding utf8BOM
    node scripts/notices.mjs "$payload/RMusic-Notices.txt"
    if ($LASTEXITCODE -ne 0) { throw 'Cannot generate third-party notices' }
    $name = "RMusic-v$version-windows-x64.zip"
    $file = Join-Path $folder.FullName $name
    $inputs = @('rmusic.exe', 'RMusic-Readme.txt', 'RMusic-License.txt', 'RMusic-Notices.txt') |
        ForEach-Object { Join-Path $payload $_ }
    Compress-Archive -LiteralPath $inputs -DestinationPath $file -Force
    $setup = Join-Path $folder.FullName "RMusic-v$version-windows-x64-setup.exe"
    $compiler = $env:MAKENSIS
    if (-not $compiler) { $compiler = Join-Path ${env:ProgramFiles(x86)} 'NSIS/makensis.exe' }
    if (-not (Test-Path -LiteralPath $compiler)) { $compiler = (Get-Command makensis.exe -ErrorAction Stop).Source }
    & $compiler /V2 /INPUTCHARSET UTF8 "/DVERSION=$version" "/DPAYLOAD=$payload" "/DOUTPUT=$setup" scripts/installer.nsi
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $setup)) { throw 'Installer build failed' }
    foreach ($item in @($file, $setup)) {
        $sha = (Get-FileHash -LiteralPath $item -Algorithm SHA256).Hash.ToLowerInvariant()
        Set-Content -LiteralPath "$item.sha256" -Value "$sha  $(Split-Path -Leaf $item)" -Encoding ascii
    }
} finally {
    Pop-Location
}
