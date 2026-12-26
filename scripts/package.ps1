# 独立构建 主题安装器。保留旧命令的产品参数。
param([ValidateSet("Theme")][string]$Product="Theme")
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Split-Path -Parent $PSScriptRoot
$hostTarget = ((& rustc -vV | Select-String '^host: ').Line -replace '^host: ', '').Trim()
$arch = switch ($hostTarget) {
    'x86_64-pc-windows-msvc' { 'x64' }
    'aarch64-pc-windows-msvc' { 'arm64' }
    default { throw "需要 Windows x64 或 arm64 MSVC 工具链，当前为 $hostTarget" }
}

# 许可文本直接来自锁定的本地依赖，忽略个人路径和构建环境变量。
function Get-DependencyNotices($packages) {
    $text = [Text.StringBuilder]::new()
    [void]$text.AppendLine('Codex Theme · 第三方组件和许可')
    foreach ($item in ($packages | Where-Object source | Sort-Object name, version)) {
        $folder = Split-Path -Parent $item.manifest_path
        [void]$text.AppendLine().AppendLine("=== $($item.name) $($item.version) · $($item.license) ===")
        [void]$text.AppendLine("https://crates.io/crates/$($item.name)/$($item.version)")
        $files = @(Get-ChildItem -LiteralPath $folder -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE|UNLICENSE)')
        if ($item.name -eq 'rquickjs-sys') {
            $files += Get-Item -LiteralPath (Join-Path $folder 'quickjs/LICENSE')
        }
        foreach ($file in $files) {
            [void]$text.AppendLine().AppendLine([IO.File]::ReadAllText($file.FullName))
        }
    }
    return $text.ToString()
}

function New-ThemeArchive($path,$exe,$prefix,$instructions,$notices) {
    $zip = [IO.Compression.ZipFile]::Open($path,[IO.Compression.ZipArchiveMode]::Create,[Text.Encoding]::UTF8)
    try {
        $level = [IO.Compression.CompressionLevel]::Optimal
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$exe,$prefix+[IO.Path]::GetFileName($exe),$level)
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,(Join-Path $root $instructions),$prefix+'使用说明.txt',$level)
        foreach($font in @('GoogleSansCode.ttf','GoogleSansFlex.ttf','Inter.ttf','SarasaMonoSlabSC-Regular.ttf','SarasaUiSC-Regular.ttf','OFL.txt')){
            $source = "assets/fonts/$font"
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,(Join-Path $root $source),$prefix+$source,$level)
        }
        $entry=$zip.CreateEntry($prefix+'第三方许可.txt',$level)
        $writer=[IO.StreamWriter]::new($entry.Open(),[Text.Encoding]::UTF8)
        try{$writer.Write($notices)}finally{$writer.Dispose()}
    }finally{$zip.Dispose()}
}

Push-Location -LiteralPath $root
$previous=$env:THEME_PAYLOAD
$payload=$null
try {
    $env:THEME_PAYLOAD=$null
    $metadata = & cargo metadata --locked --filter-platform $hostTarget --format-version 1 | ConvertFrom-Json
    if($LASTEXITCODE -ne 0){throw '读取依赖失败'}
    $bin=Join-Path $metadata.target_directory "$hostTarget/release"
    $dist=Join-Path $root 'dist'
    [void][IO.Directory]::CreateDirectory($dist)
    $notices = (Get-DependencyNotices $metadata.packages) + [Environment]::NewLine + [IO.File]::ReadAllText((Join-Path $root 'docs/主题许可.txt'))
    & cargo build --locked --release --target $hostTarget -p codex-theme --bin CodexThemeService
    if($LASTEXITCODE -ne 0){throw '主题服务编译失败'}
    $payload=Join-Path $dist ([IO.Path]::GetRandomFileName())
    New-ThemeArchive $payload (Join-Path $bin 'CodexThemeService.exe') '' 'docs/CodexTheme.txt' $notices
    $env:THEME_PAYLOAD=$payload
    & cargo build --locked --release --target $hostTarget -p codex-theme --bin CodexTheme-Setup
    if($LASTEXITCODE -ne 0){throw '安装程序编译失败'}
    $delivery=Join-Path $dist "CodexTheme-Setup-$arch.exe"
    Copy-Item -LiteralPath (Join-Path $bin 'CodexTheme-Setup.exe') -Destination $delivery -Force
    Get-Item -LiteralPath $delivery | Select-Object FullName,Length
} finally {
    $env:THEME_PAYLOAD=$previous
    if($payload -and (Test-Path -LiteralPath $payload)){Remove-Item -LiteralPath $payload}
    Pop-Location
}
