param([Parameter(Mandatory)][string]$ClientFile)
$ErrorActionPreference = 'Stop'
try {
    $client = (Get-Content -LiteralPath $ClientFile -Raw | ConvertFrom-Json -ErrorAction Stop).installed
} catch {
    throw 'Die Desktop-Client-Datei konnte nicht gelesen werden.'
}
if ($client.client_id -notmatch '^[a-zA-Z0-9-]+\.apps\.googleusercontent\.com$' -or
    [string]::IsNullOrWhiteSpace($client.client_secret)) {
    throw 'Bitte die JSON-Datei eines Google OAuth-Desktop-Clients verwenden.'
}
$json = @{client_id = $client.client_id; client_secret = $client.client_secret} | ConvertTo-Json -Compress
$directory = Join-Path $PSScriptRoot '../src-tauri'
$target = Join-Path $directory 'google-client.local.json'
$temporary = Join-Path $directory ([guid]::NewGuid().ToString())
try {
    [IO.File]::WriteAllBytes($temporary, [Text.Encoding]::UTF8.GetBytes($json))
    if ([IO.File]::Exists($target)) {
        [IO.File]::Replace($temporary, $target, [NullString]::Value)
    } else {
        [IO.File]::Move($temporary, $target)
    }
} finally {
    [IO.File]::Delete($temporary)
}
Write-Output 'Google-Client fuer den naechsten Jarvis-Build eingerichtet.'
