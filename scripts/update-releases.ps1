#requires -Version 5.1
<#
.SYNOPSIS
    Refresh docs/releases.json from GitHub Releases for Oct1AtJoe/FocusWindow.
.DESCRIPTION
    Calls `gh api` using the caller's existing GitHub CLI auth (no hardcoded token)
    and writes a static JSON manifest consumed by docs/app.js.
#>
param(
    [string]$Repo = 'Oct1AtJoe/FocusWindow',
    [string]$OutputPath = (Join-Path (Split-Path -Parent $PSScriptRoot) 'docs\releases.json'),
    [int]$Limit = 30
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function ConvertTo-ReleaseVersion {
    param([string]$Tag)
    if ($Tag -match '^v?(\d+)\.(\d+)\.(\d+)') {
        return [version]::new([int]$Matches[1], [int]$Matches[2], [int]$Matches[3])
    }
    return [version]::new(0, 0, 0)
}

function ConvertFrom-ReleaseMarkdown {
    param([string]$Body)
    [System.Collections.Generic.List[object]]$sections = New-Object 'System.Collections.Generic.List[object]'
    $currentTitle = '更新内容'
    [System.Collections.Generic.List[string]]$currentItems = New-Object 'System.Collections.Generic.List[string]'
    $skip = $false

    $lines = ($Body -replace "`r`n", "`n") -split "`n"
    foreach ($rawLine in $lines) {
        $trimmed = $rawLine.Trim()
        if ([string]::IsNullOrWhiteSpace($trimmed) -or $trimmed.StartsWith('>')) {
            continue
        }
        if ($trimmed -match '^#{2,3}\s+(.+)$') {
            if ($currentItems.Count -gt 0 -and -not $skip) {
                $sections.Add([PSCustomObject]@{ title = $currentTitle; items = $currentItems.ToArray() })
            }
            $currentItems = New-Object 'System.Collections.Generic.List[string]'
            $heading = $Matches[1].Trim()
            # 跳过重复的版本标题和校验/产物段（页面已结构化展示大小与 SHA-256）
            $skip = ($heading -match '校验|产物|^Focus Window v\d')
            $currentTitle = $heading
            continue
        }
        if ($skip) { continue }
        if ($trimmed -match '^[-*]\s+(.+)$') {
            $text = $Matches[1].Trim()
            $text = [regex]::Replace($text, '\*\*(.+?)\*\*', '$1')
            $text = [regex]::Replace($text, '\[(.+?)\]\([^)]+\)', '$1')
            $text = $text -replace '`', ''
            if ($rawLine.StartsWith('  ') -and $currentItems.Count -gt 0) {
                $currentItems[$currentItems.Count - 1] = "$($currentItems[$currentItems.Count - 1]) $text"
            } else {
                $currentItems.Add($text)
            }
        }
    }
    if ($currentItems.Count -gt 0 -and -not $skip) {
        $sections.Add([PSCustomObject]@{ title = $currentTitle; items = $currentItems.ToArray() })
    }
    return ,$sections.ToArray()
}

[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$rawJson = & gh api "repos/$Repo/releases?per_page=$Limit"
if ($LASTEXITCODE -ne 0) {
    throw "gh api failed for $Repo (exit $LASTEXITCODE)"
}

$rawReleases = ($rawJson -join "`n") | ConvertFrom-Json
$cutoff = [version]::new(1, 3, 1)
$items = New-Object 'System.Collections.Generic.List[object]'

foreach ($rel in $rawReleases) {
    if ($rel.draft -or $rel.prerelease) { continue }
    $asset = $rel.assets | Where-Object { $_.name -ieq 'FocusWindow.exe' } | Select-Object -First 1
    if (-not $asset) { continue }

    $sha256 = ''
    if ($asset.PSObject.Properties['digest'] -and $asset.digest) {
        $sha256 = ($asset.digest -replace '^sha256:', '').ToLowerInvariant()
    }
    $ver = ConvertTo-ReleaseVersion -Tag $rel.tag_name
    $licenseKind = if ($ver -ge $cutoff) { 'proprietary' } else { 'mit' }
    $published = [string]$rel.published_at
    $datePart = if ($published.Length -ge 10) { $published.Substring(0, 10) } else { $published }
    $name = if ([string]::IsNullOrWhiteSpace($rel.name)) { "Focus Window $($rel.tag_name)" } else { [string]$rel.name }

    $items.Add([PSCustomObject]@{
        tag = [string]$rel.tag_name
        name = $name
        publishedAt = $published
        date = $datePart
        url = [string]$rel.html_url
        license = $licenseKind
        asset = [PSCustomObject]@{
            name = [string]$asset.name
            size = [long]$asset.size
            sha256 = $sha256
            downloadUrl = [string]$asset.browser_download_url
        }
        sections = (ConvertFrom-ReleaseMarkdown -Body ([string]$rel.body))
    })
}

if ($items.Count -eq 0) {
    throw "No published FocusWindow.exe releases found in $Repo"
}

$payload = [PSCustomObject]@{
    latestTag = $items[0].tag
    latestDownloadUrl = "https://github.com/$Repo/releases/latest/download/FocusWindow.exe"
    generatedAt = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
    releases = $items.ToArray()
}

$outDir = Split-Path -Parent $OutputPath
if (-not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
}
$jsonText = ($payload | ConvertTo-Json -Depth 6) + "`n"
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($OutputPath, $jsonText, $utf8NoBom)
Write-Output "Updated $OutputPath ($($items.Count) releases, latest=$($items[0].tag), sha256=$($items[0].asset.sha256))"
