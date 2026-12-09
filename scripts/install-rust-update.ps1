param(
 [Parameter(Mandatory=$true)][string]$Stage,
 [Parameter(Mandatory=$true)][string]$Target,
 [Parameter(Mandatory=$true)][int]$TrayPid,
 [Parameter(Mandatory=$true)][int]$UpdaterPid
)
$ErrorActionPreference = 'Stop'
$files = @('Print-Agent.exe','Print-Settings.exe')
$backup = Join-Path $Stage 'backup'
$success = $false
$trayStopped = $false
$coreDrained = $false
$ownsStop = $false
$stopOwner = 'stop-for-update-' + [Guid]::NewGuid().ToString()
$reason = ''
function UpdateLog([string]$message) {
 # Match Rust writer's lock and exact numbered archive names.
 $path=Join-Path $Target 'rust-update.log'
 $lock=$null
 try {
   $lock=[IO.File]::Open(($path+'.lock'),[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
   foreach($p in @($path,($path+'.1'),($path+'.2'),($path+'.3'))){
     if(Test-Path -LiteralPath $p){
       $item=Get-Item -LiteralPath $p -Force
       if($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){return}
       if($p -ne $path -and $item.LastWriteTimeUtc -lt [DateTime]::UtcNow.AddDays(-7)){Remove-Item -LiteralPath $p -Force -ErrorAction Stop}
     }
   }
   if($message.Length -gt 16000){$message=$message.Substring(0,16000)}
   $line=("{0} {1}" -f (Get-Date -Format s),$message)
   if((Test-Path -LiteralPath $path) -and ((Get-Item -LiteralPath $path).Length+[Text.Encoding]::UTF8.GetByteCount($line)+5 -gt 1MB)){
     if(Test-Path -LiteralPath ($path+'.3')){Remove-Item -LiteralPath ($path+'.3') -Force -ErrorAction Stop}
     for($n=2;$n -ge 1;$n--){
       if(Test-Path -LiteralPath ($path+'.'+$n)){Move-Item -LiteralPath ($path+'.'+$n) -Destination ($path+'.'+($n+1)) -ErrorAction Stop}
     }
     Move-Item -LiteralPath $path -Destination ($path+'.1') -ErrorAction Stop
   }
   Add-Content -LiteralPath $path -Encoding UTF8 -Value $line
 } catch {} finally {if($lock){$lock.Dispose()}}
}
function UpdateProgress([int]$percent,[string]$stage,[string]$message) {
 try {
  $json=@{percent=$percent;stage=$stage;message=$message}|ConvertTo-Json -Compress
  $encoding=New-Object System.Text.UTF8Encoding($false)
  $tmp=Join-Path $Target 'rust-update-progress.json.tmp'
  $dest=Join-Path $Target 'rust-update-progress.json'
  [IO.File]::WriteAllText($tmp,$json,$encoding)
  if(Test-Path -LiteralPath $dest){Remove-Item -LiteralPath $dest -Force}
  Move-Item -LiteralPath $tmp -Destination $dest
 } catch {}
}
$installLock = $null
# Fail before any progress changes, drain, rollback or restart if another
# installer owns the lock. The handle is released by Windows on process exit.
try {
 $installLock = [IO.File]::Open((Join-Path $Target 'rust-update-install.lock'),[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
 [IO.File]::WriteAllText((Join-Path $Stage 'installer-ready'),'ready')
} catch {
 if($null -ne $installLock){$installLock.Dispose()}
 exit 1
}
try {
 foreach($file in $files) {
  if(-not (Test-Path -LiteralPath (Join-Path $Stage $file) -PathType Leaf)) {
   throw "Update package missing $file"
  }
 }
 # Wait for the updater to exit before touching processes or files.
 if($UpdaterPid -gt 0) {
   try {Wait-Process -Id $UpdaterPid -Timeout 30 -ErrorAction SilentlyContinue} catch {}
   if(Get-Process -Id $UpdaterPid -ErrorAction SilentlyContinue) {throw 'Updater is still running'}
 }
 if(-not (Test-Path -LiteralPath (Join-Path $Stage 'installer-commit') -PathType Leaf)) {throw 'Updater handoff was not committed'}
 # Validate Settings before draining the Core; never stop a printer merely
 # because Settings is open or an archive failed to stage.
 UpdateProgress 91 'waiting-settings' 'Đang chờ đóng Print Settings để cài đặt an toàn...'
 $closed = $false
 for($try=0;$try -lt 60;$try++) {
   if(-not (Get-Process -Name 'Print-Settings' -ErrorAction SilentlyContinue)) {$closed=$true;break}
   Start-Sleep -Seconds 2
 }
 if(-not $closed) {throw 'Print Settings still open; update deferred'}
 if($TrayPid -le 0 -or -not (Get-Process -Id $TrayPid -ErrorAction SilentlyContinue)) {throw 'Tray process is no longer running'}
 # The Core checks this flag only between jobs. Never overwrite an operator's
 # existing stop request. The installer owns this unique request.
 $pidFile = Join-Path $Target 'rust-core-active.pid'
 $stopFile = Join-Path $Target 'rust-stop-request.flag'
 $corePid = 0
 if(Test-Path -LiteralPath $pidFile) {
   if(-not [int]::TryParse((Get-Content -LiteralPath $pidFile -Raw).Trim(),[ref]$corePid)) {throw 'Invalid Core PID'}
   if($corePid -gt 0 -and (Get-Process -Id $corePid -ErrorAction SilentlyContinue)) {
     $stream = [IO.File]::Open($stopFile,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
     try {
       $data = [Text.Encoding]::ASCII.GetBytes($stopOwner)
       $stream.Write($data,0,$data.Length)
     } finally {$stream.Dispose()}
     $ownsStop = $true
     UpdateProgress 92 'waiting' 'Đang chờ Print Agent hoàn thành job và dừng an toàn...'
     for($try=0;$try -lt 300;$try++) {
       if(-not (Get-Process -Id $corePid -ErrorAction SilentlyContinue)) {break}
       Start-Sleep -Seconds 1
     }
     if(Get-Process -Id $corePid -ErrorAction SilentlyContinue) {throw 'Core is still running; update deferred'}
     $coreDrained = $true
   }
 }
 # Settings may have been reopened during the drain. If so, recover the
 # tray/Core without replacing any executable.
 if(Get-Process -Name 'Print-Settings' -ErrorAction SilentlyContinue) {throw 'Print Settings reopened; update deferred'}
 UpdateProgress 94 'installing' 'Đang sao lưu và thay thế hai EXE...'
 # Stop only the tray process. Do not stop unrelated C# apps.
 if($TrayPid -gt 0) {Stop-Process -Id $TrayPid -ErrorAction SilentlyContinue; $trayStopped=$true}
 Start-Sleep -Milliseconds 600
 New-Item -ItemType Directory -Path $backup -Force | Out-Null
 foreach($file in $files) {
   $old=Join-Path $Target $file
   if(Test-Path -LiteralPath $old) {
     Copy-Item -LiteralPath $old -Destination (Join-Path $backup $file) -Force -ErrorAction Stop
   }
 }
 # Retry briefly for antivirus / shell release of EXE handles.
 $applied=$false
 for($try=0;$try -lt 30;$try++) {
   try {
     foreach($file in $files) {
       Copy-Item -LiteralPath (Join-Path $Stage $file) -Destination (Join-Path $Target $file) -Force -ErrorAction Stop
     }
     $applied=$true
     break
   } catch {Start-Sleep -Seconds 2}
 }
 if(-not $applied){throw 'Unable to replace executables after retry'}
 $success=$true
 UpdateProgress 99 'restarting' 'Đã cài đặt xong; đang khởi động lại Print Agent...'
 UpdateLog 'Automatic Rust update installed successfully, restarting Print Agent'
} catch {
 $reason=$_.Exception.Message
 foreach($file in $files) {
   $old=Join-Path $backup $file
   if(Test-Path -LiteralPath $old) {
     try {Copy-Item -LiteralPath $old -Destination (Join-Path $Target $file) -Force -ErrorAction Stop} catch {}
   }
 }
 UpdateProgress 0 'error' ("Cập nhật bị hoãn hoặc thất bại: $reason")
 UpdateLog ("Automatic update deferred/failed, rollback attempted: $reason")
} finally {
 # Remove only the installer's own request if it has not been consumed.
 # Do not restart a Core that is still printing.
 if($ownsStop) {
   try {
     if((Test-Path -LiteralPath $stopFile) -and ((Get-Content -LiteralPath $stopFile -Raw) -eq $stopOwner)) {
       Remove-Item -LiteralPath $stopFile -Force
     } elseif($corePid -gt 0) {
       # Core consumed the stop request; allow its normal exit to finish.
       try {Wait-Process -Id $corePid -Timeout 10 -ErrorAction SilentlyContinue} catch {}
     }
     if($corePid -gt 0 -and -not (Get-Process -Id $corePid -ErrorAction SilentlyContinue)) {$coreDrained=$true}
   } catch {UpdateLog "Stop request recovery failed: $_"}
 }
 if($coreDrained -and -not $trayStopped -and -not $success) {
   # Restart the original tray/Core after a deferred install, only if the
   # tray is still present and the Core actually exited.
   if($TrayPid -gt 0 -and (Get-Process -Id $TrayPid -ErrorAction SilentlyContinue)) {
     try {
       Stop-Process -Id $TrayPid -ErrorAction Stop
       $trayStopped=$true
     } catch {UpdateLog "Tray recovery failed: $_"}
   }
 }
 # Never alter config.ini, agent-id.txt, xlsx, job state or PDF files.
 if($success -or $trayStopped) {
   $agent=Join-Path $Target 'Print-Agent.exe'
   if(Test-Path -LiteralPath $agent) {
     try {Start-Process -FilePath $agent -WorkingDirectory $Target} catch {UpdateLog "Agent restart failed: $_"}
   }
 }
 if($success) {
   UpdateProgress 100 'completed' 'Cập nhật thành công, Print Agent đã được khởi động lại'
   try {Remove-Item -LiteralPath $Stage -Recurse -Force -ErrorAction SilentlyContinue} catch {}
 }
 if($null -ne $installLock){$installLock.Dispose()}
}
