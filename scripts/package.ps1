$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root 'dist'
$name = 'ily_gfs_minecraftidle-1.0.2.c7s.zip'
$output = Join-Path $dist $name
New-Item -ItemType Directory -Force -Path $dist | Out-Null

Add-Type -AssemblyName System.IO.Compression
$stream = [IO.File]::Open($output, [IO.FileMode]::Create, [IO.FileAccess]::ReadWrite)
try {
    $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
    try {
        $paths = @('Metadata.toml', 'backend/Cargo.toml', 'backend/src', 'frontend/package.json', 'frontend/src', 'frontend/public', 'migrations')
        $directories = [Collections.Generic.HashSet[string]]::new()
        foreach ($path in $paths) {
            $item = Get-Item -LiteralPath (Join-Path $root $path)
            $files = if ($item.PSIsContainer) { Get-ChildItem -LiteralPath $item.FullName -File -Recurse | Sort-Object FullName } else { $item }
            foreach ($file in $files) {
                $relative = [IO.Path]::GetRelativePath($root, $file.FullName).Replace('\', '/')
                $parent = ''
                foreach ($part in ($relative.Split('/') | Select-Object -SkipLast 1)) {
                    $parent += "$part/"
                    if ($directories.Add($parent)) { $zip.CreateEntry($parent) | Out-Null }
                }
                $entry = $zip.CreateEntry($relative, [IO.Compression.CompressionLevel]::Optimal)
                $inputStream = [IO.File]::OpenRead($file.FullName)
                try {
                    $entryStream = $entry.Open()
                    try { $inputStream.CopyTo($entryStream) } finally { $entryStream.Dispose() }
                } finally { $inputStream.Dispose() }
            }
        }
    } finally { $zip.Dispose() }
} finally { $stream.Dispose() }

$hash = (Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath "$output.sha256" -Encoding ascii -Value "$hash  $name"
Get-Item -LiteralPath $output, "$output.sha256"
