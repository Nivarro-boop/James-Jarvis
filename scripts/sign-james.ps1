<#
.SYNOPSIS
  Signiert James.exe (oder andere Dateien) mit einem Code-Signing-Zertifikat, ohne Azure.

.DESCRIPTION
  Das Zertifikat kommt aus dem Windows-Zertifikatspeicher oder aus einer PFX-Datei.
  Zertifikate auf USB-Token oder in der Cloud (Certum SimplySign, SSL.com eSigner, DigiCert KeyLocker, Sectigo)
  erscheinen nach der Einrichtung der Anbieter-Software im Speicher „Eigene Zertifikate“; signtool nutzt den Schlüssel
  dort, ohne dass er den Token verlässt.

  Signiert wird mit SHA-256 und einem Zeitstempel. Mit Zeitstempel bleibt die Signatur gültig, auch wenn das
  Zertifikat später abläuft. Danach prüft das Skript die Signatur.

.EXAMPLE
  .\scripts\sign-james.ps1
  Nimmt das einzige gültige Code-Signing-Zertifikat aus dem Speicher und signiert src-tauri\target\release\jarvis.exe.

.EXAMPLE
  .\scripts\sign-james.ps1 -Thumbprint 0123456789ABCDEF0123456789ABCDEF01234567
  Wählt ein bestimmtes Zertifikat, wenn mehrere vorhanden sind.

.EXAMPLE
  .\scripts\sign-james.ps1 -PfxPath C:\Zertifikate\james.pfx
  Signiert mit einer PFX-Datei. Das Passwort kommt aus JAMES_PFX_PASSWORD oder wird abgefragt.
#>
param(
  [string[]]$Files = @("src-tauri\target\release\jarvis.exe"),
  [string]$Thumbprint,
  [string]$PfxPath,
  # Zeitstempel-Dienst der Zertifizierungsstelle; ein leerer Wert signiert ohne Zeitstempel (nur zum Testen).
  [string]$TimestampUrl = "http://timestamp.digicert.com",
  [string]$Description = "James",
  # Nur für Tests mit einem selbst erstellten Zertifikat: Die Kette muss dann nicht vertrauenswürdig sein.
  [switch]$AllowUntrusted
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

function Find-SignTool {
  $command = Get-Command signtool.exe -ErrorAction SilentlyContinue
  if ($command) { return $command.Source }
  $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
  $tool = Get-ChildItem $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.Directory.Name -eq "x64" } |
    Sort-Object { [version]($_.Directory.Parent.Name -replace '[^0-9.]', '') } -Descending |
    Select-Object -First 1
  if (-not $tool) { throw "signtool.exe fehlt. Im Visual Studio Installer das Windows 11 SDK hinzufügen." }
  return $tool.FullName
}

function Find-Certificate {
  $now = Get-Date
  $all = @(Get-ChildItem Cert:\CurrentUser\My, Cert:\LocalMachine\My -CodeSigningCert -ErrorAction SilentlyContinue |
      Where-Object { $_.HasPrivateKey -and $_.NotAfter -gt $now -and $_.NotBefore -lt $now })
  if ($Thumbprint) {
    $wanted = $Thumbprint -replace '\s', ''
    $match = @($all | Where-Object { $_.Thumbprint -eq $wanted })
    if ($match.Count -eq 0) { throw "Kein gültiges Code-Signing-Zertifikat mit Fingerabdruck $wanted gefunden." }
    return $match[0]
  }
  if ($all.Count -eq 0) {
    throw "Kein Code-Signing-Zertifikat gefunden. Token einstecken bzw. Signier-Software des Anbieters starten, oder -PfxPath angeben."
  }
  $unique = @($all | Sort-Object Thumbprint -Unique)
  if ($unique.Count -gt 1) {
    $list = ($unique | ForEach-Object { "  $($_.Thumbprint)  $($_.Subject)  bis $($_.NotAfter.ToString('dd.MM.yyyy'))" }) -join "`n"
    throw "Mehrere Zertifikate gefunden. Eines mit -Thumbprint wählen:`n$list"
  }
  return $unique[0]
}

# signtool schreibt Fehler nach stderr; Windows PowerShell würde daraus sonst einen Abbruch ohne eigene Meldung machen.
function Invoke-SignTool([string[]]$Arguments) {
  $previous = $ErrorActionPreference
  $ErrorActionPreference = "Continue"
  & $script:signtool @Arguments 2>&1 | ForEach-Object { Write-Host "  $_" }
  $code = $LASTEXITCODE
  $ErrorActionPreference = $previous
  return $code
}

$script:signtool = Find-SignTool
# @(...) hält auch eine einzelne Datei als Liste; sonst zerlegt das Splatting den Pfad in Buchstaben.
$targets = @(foreach ($file in $Files) {
  $path = if ([System.IO.Path]::IsPathRooted($file)) { $file } else { Join-Path $root $file }
  if (-not (Test-Path $path -PathType Leaf)) { throw "Datei fehlt: $path. Zuerst bauen: npm run tauri build -- --no-bundle" }
  (Resolve-Path $path).Path
})

$arguments = @("sign", "/fd", "SHA256", "/d", $Description)
if ($TimestampUrl) { $arguments += @("/tr", $TimestampUrl, "/td", "SHA256") }
else { Write-Warning "Ohne Zeitstempel: Die Signatur gilt nur, solange das Zertifikat gültig ist." }

if ($PfxPath) {
  if (-not (Test-Path $PfxPath -PathType Leaf)) { throw "PFX-Datei fehlt: $PfxPath" }
  $password = $env:JAMES_PFX_PASSWORD
  if (-not $password) {
    $secure = Read-Host "Passwort der PFX-Datei" -AsSecureString
    $password = [Runtime.InteropServices.Marshal]::PtrToStringUni([Runtime.InteropServices.Marshal]::SecureStringToGlobalAllocUnicode($secure))
  }
  $arguments += @("/f", (Resolve-Path $PfxPath).Path, "/p", $password)
  Write-Host "Zertifikat: $PfxPath"
} else {
  $certificate = Find-Certificate
  $arguments += @("/sha1", $certificate.Thumbprint)
  if ($certificate.PSParentPath -like "*LocalMachine*") { $arguments += "/sm" }
  Write-Host "Zertifikat: $($certificate.Subject) (bis $($certificate.NotAfter.ToString('dd.MM.yyyy')))"
}

$code = Invoke-SignTool ($arguments + $targets)
if ($code -ne 0) { throw "signtool konnte nicht signieren (Exit-Code $code)." }

foreach ($target in $targets) {
  if ($AllowUntrusted) {
    $signature = Get-AuthenticodeSignature $target
    if (-not $signature.SignerCertificate) { throw "Keine Signatur in $target." }
    Write-Host "Signiert (Testzertifikat, Status $($signature.Status)): $target"
  } else {
    if ((Invoke-SignTool @("verify", "/pa", "/q", $target)) -ne 0) { throw "Die Signatur von $target ist nicht vertrauenswürdig. Stammt das Zertifikat von einer anerkannten Zertifizierungsstelle?" }
    Write-Host "Signiert und geprüft: $target"
  }
}
