# 只处理指定的程序文件。下载与安装可能跨盘，先复制到目标旁，校验后原子替换。
$ErrorActionPreference = 'Stop'
$target = $env:BOOKMARK_TARGET
$source = $env:BOOKMARK_STAGE
$backup = $target + '.bak'
$near = $target + '.' + [guid]::NewGuid().ToString('N') + '.tmp'
$swapped = $false
try {
    $old = Get-Process -Id ([int]$env:BOOKMARK_PID) -ErrorAction SilentlyContinue
    if ($old -and !$old.WaitForExit(60000)) { throw '等待退出超时' }
    if ([IO.Path]::GetExtension($target) -ne '.exe') { throw '更新目标无效' }
    [IO.File]::Copy($source, $near, $false)
    if ((Get-FileHash -LiteralPath $near).Hash -ne $env:BOOKMARK_HASH) { throw '更新文件校验失败' }
    if ([IO.File]::Exists($backup)) {
        [IO.File]::Move($backup, $backup + '.' + [guid]::NewGuid().ToString('N'))
    }
    [IO.File]::Copy($target, $backup, $false)
    if ((Get-FileHash -LiteralPath $backup).Hash -ne (Get-FileHash -LiteralPath $target).Hash) { throw '旧版备份失败' }
    [IO.File]::Replace($near, $target, $near + '.old')
    $swapped = $true
    Start-Process -FilePath $target -WorkingDirectory ([IO.Path]::GetDirectoryName($target))
} catch {
    [IO.File]::WriteAllText($source + '.error', $_.Exception.Message)
    if ($swapped) { [IO.File]::Copy($backup, $target, $true) }
    if (!$old -or $old.HasExited) { Start-Process -FilePath $target -WorkingDirectory ([IO.Path]::GetDirectoryName($target)) }
    exit 1
} finally {
    if ([IO.File]::Exists($near)) { [IO.File]::Delete($near) }
    [IO.File]::Delete($source)
    [IO.File]::Delete($near + '.old')
}
