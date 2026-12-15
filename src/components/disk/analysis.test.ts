import { expect, it } from 'vitest'
import { fileType, isProtected, libraryRoot } from './analysis'


it('uses the final suffix, independently of case and parent folder names', () => {
  expect(fileType('C:\\tmp.zip\\ext4.VHDX')).toBe('虚拟磁盘')
  expect(fileType('a.tar.gz')).toBe('压缩包')
  expect(fileType('build.PDB')).toBe('开发产物')
  expect(fileType('no-extension')).toBe('其他')
})
it('distinguishes library roots, user content and protected paths', () => {
  expect(libraryRoot('C:\\Users\\Alice\\Downloads')).toBe(true)
  expect(libraryRoot('C:\\Users\\Alice\\Downloads\\old')).toBe(false)
  for (const path of ['C:\\Windows\\Logs','D:\\ubuntu.VHDX','D:\\src\\.git\\index','D:\\AppData\\Local\\Browser'])
    expect(isProtected(path)).toBe(true)
  for (const path of ['C:\\WindowsOld','D:\\AppData\\Local\\Temp\\file','D:\\src\\targets'])
    expect(isProtected(path)).toBe(false)
})
