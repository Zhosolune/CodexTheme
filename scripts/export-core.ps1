# 仅导出指定提交里维护的共享核心，不包含产品入口、配置或构建产物。
param([string]$Revision = 'HEAD')
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$tree=git -C $root rev-parse --verify --end-of-options "$Revision^{tree}"
if ($LASTEXITCODE -or $tree -notmatch '^[a-f0-9]{40,64}$') {throw '无法解析源码版本'}
$dist=Join-Path $root 'dist'
[void][IO.Directory]::CreateDirectory($dist)
$out=Join-Path $dist ("CodexTheme-Core-"+$tree.Substring(0,12)+".zip")
git -C $root archive --format=zip --output=$out $tree -- packages/theme-core assets/fonts docs/主题包.md docs/主题许可.txt
if($LASTEXITCODE){throw '导出共享核心失败'}
Get-Item -LiteralPath $out | Select-Object FullName,Length
