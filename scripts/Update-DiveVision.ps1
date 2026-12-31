[CmdletBinding()]
param([switch]$CheckOnly, [switch]$DownloadOnly)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Join-Path $env:LOCALAPPDATA 'BUADive-Computer'
$live = Join-Path $root 'vision-pack'
$rev = '08b515f82767d32fde8d02672fb1822b109b6902'
$url = "https://huggingface.co/alisharjeell/dive-vision-0.8b-gguf/resolve/$rev"
$pack = @(
    @{Name='dive-vision-0.8b-Q4_K_M.gguf'; Bytes=534707392; Hash='8c5473ac40cb8e18301ec347b6fadd922fba990cfc8057bc2a7e62ae0fa75c56'},
    @{Name='dive-vision-0.8b.mmproj-Q8_0.gguf'; Bytes=115923136; Hash='833083ec46616f7ea99d37dde723c4ccfbb01912623f450ec91c9d37a7c15281'},
    @{Name='dive_vision_ril.gbnf'; Bytes=1336; Hash='01a4677b990a95a840b891a2aaed4a3476f0e0f471175ed41f62880ef9cad5c3'}
)
function Test-VisionFile($file, $entry) {
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) {return $false}
    if ((Get-Item -LiteralPath $file).Length -ne $entry.Bytes) {return $false}
    return (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -eq $entry.Hash
}
if ($env:BUADIVE_VISION_MODEL -or $env:BUADIVE_VISION_MMPROJ) {throw 'Custom model path detected. Check BUADIVE_VISION_MODEL and BUADIVE_VISION_MMPROJ.'}
if (!(Test-Path -LiteralPath $live -PathType Container)) {throw "Existing pack missing at $live"}
$needed = @()
foreach ($entry in $pack) {
    $file = Join-Path $live $entry.Name
    if (Test-VisionFile $file $entry) {Write-Host "Verified v2.5  $($entry.Name)"}
    else {Write-Host "Needs update   $($entry.Name)"; $needed += $entry}
}
if (!$needed.Count) {Write-Host 'Dive Vision v2.5 verified.'; return}
if ($CheckOnly) {return}
$stage = Join-Path ([IO.Path]::GetTempPath()) "BUADive-vision-$rev"
[void][IO.Directory]::CreateDirectory($stage)
foreach ($entry in $needed) {
    $tmp = Join-Path $stage $entry.Name
    if (Test-VisionFile $tmp $entry) {continue}
    Write-Host "Downloading $($entry.Name)"
    $partial = "$tmp.$([guid]::NewGuid()).part"
    & curl.exe --fail --location --proto '=https' --proto-redir '=https' --retry 2 --connect-timeout 20 --progress-bar --output $partial "$url/$($entry.Name)"
    if ($LASTEXITCODE -ne 0) {throw 'Download failed. Installed files are unchanged.'}
    if (!(Test-VisionFile $partial $entry)) {throw "Size or SHA256 mismatch. Installed files are unchanged. Check $partial"}
    Move-Item -LiteralPath $partial -Destination $tmp -Force
}
if ($DownloadOnly) {Write-Host "Verified downloads at $stage"; return}
if (Get-Process -Name buadive -ErrorAction SilentlyContinue) {throw 'Exit BUA Dive completely and run this updater again. Verified downloads will be reused.'}
$backup = Join-Path $root ("vision-backup-" + [guid]::NewGuid())
[void][IO.Directory]::CreateDirectory($backup)
Write-Host "Backup folder $backup"
$changed = @()
try {
    foreach ($entry in $needed) {
        $tmp = Join-Path $stage $entry.Name
        $dest = Join-Path $live $entry.Name
        if (!(Test-VisionFile $tmp $entry)) {throw 'Staged file changed.'}
        if (!(Test-Path -LiteralPath $dest -PathType Leaf)) {throw "Original missing at $dest"}
        if (Get-Process -Name buadive -ErrorAction SilentlyContinue) {throw 'BUA Dive reopened.'}
        $saved = Join-Path $backup $entry.Name
        [IO.File]::Replace($tmp, $dest, $saved)
        $changed += $entry
    }
    foreach ($entry in $pack) {
        if (!(Test-VisionFile (Join-Path $live $entry.Name) $entry)) {throw 'Final SHA256 mismatch.'}
    }
} catch {
    $failure = $_
    foreach ($entry in $changed) {
        try { [IO.File]::Replace((Join-Path $backup $entry.Name), (Join-Path $live $entry.Name), (Join-Path $stage $entry.Name)) }
        catch {Write-Warning "Restore manually from $backup before starting BUA Dive. $_"}
    }
    throw $failure
}
Write-Host 'Verified Dive Vision v2.5 GGUF. You can reopen BUA Dive.'
