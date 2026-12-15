const groups: Record<string, string[]> = {
  虚拟磁盘: ['vhdx','vhd','avhdx','vmdk','vdi','qcow2'],
  压缩包: ['zip','rar','7z','tar','gz','bz2','xz','zst','tgz'],
  安装包与镜像: ['exe','msi','msix','appx','iso','img','wim','esd'],
  视频与音频: ['mp4','mkv','avi','mov','wmv','webm','wav','flac','mp3','m4v'],
  开发产物: ['pdb','obj','o','rlib','lib','dll','a','so','jar','apk','hap','rmeta'],
  数据与备份: ['db','sqlite','sqlite3','sql','bak','backup','dmp','dump','mdf','pst'],
  日志与缓存: ['log','trace','etl','cache','tmp'],
}
export function fileType(path: string) {
  const extension = path.split(/[\\/]/).pop()?.split('.').pop()?.toLowerCase() ?? ''
  return Object.keys(groups).find(name => groups[name].includes(extension)) ?? '其他'
}

// Keep library roots navigable. Native preflight also inspects descendants and file attributes.
export function libraryRoot(path:string) {
  return /^[a-z]:\\Users(?:\\[^\\]+){0,2}$/i.test(path)
}
export function isProtected(path:string) {
  return /\\(target|Windows|Program Files( \(x86\))?|ProgramData|\.codex|state-generic|\.git|\.ssh|\.gnupg|\.svn|\.hg|\$Recycle\.Bin|System Volume Information|\.cargo|\.aws|\.kube|\.config|Recovery|Boot|EFI|WindowsApps|PerfLogs|MSOCache|\.cargo-lock|ntuser\.dat)(\\|$)|\.(vhdx?|sys|vmdk|vdi|qcow2|avhdx)$/i.test(path)
    || /\\AppData(?!\\Local\\Temp\\)(\\|$)/i.test(path)
}
