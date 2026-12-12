import { describe, expect, it } from 'vitest'
import { filterEntries, sizeText, sortedEntries } from './directoryListing'

const entries = [
  { name: 'Report10.txt', path: 'Report10.txt', size: 30, directory: false },
  { name: 'Report2.txt', path: 'Report2.txt', size: 10, directory: false },
  { name: 'A', path: 'A', size: 0, directory: true },
  { name: 'Report1.txt', path: 'Report1.txt', size: 30, directory: false },
]
describe('目录浏览', () => {
  it('自然排序，目录总在前面，大小相同时按名称排序且不修改源数据', () => {
    expect(sortedEntries(entries, 'name')).toEqual([entries[2], entries[3], entries[1], entries[0]])
    expect(sortedEntries(entries, 'name-desc')).toEqual([entries[2], entries[0], entries[1], entries[3]])
    expect(sortedEntries(entries, 'size-desc')).toEqual([entries[2], entries[3], entries[0], entries[1]])
    expect(sortedEntries(entries, 'size')).toEqual([entries[2], entries[1], entries[3], entries[0]])
    expect(entries[0].name).toBe('Report10.txt')
  })
  it('本地筛选兼容全角、多词、大小写和空白', () => {
    expect(filterEntries(entries, ' rＥPORT　２.TxT ')).toEqual([entries[1]])
    expect(filterEntries(entries, '  ')).toBe(entries)
  })
  it('文件大小支持零字节、GB、TB 以及异常值', () => {
    expect([0, 1023, 1024, 1024 ** 2, 2.5 * 1024 ** 3, 1024 ** 4, -1, NaN].map(sizeText))
      .toEqual(['0 B', '1023 B', '1.0 KB', '1.0 MB', '2.5 GB', '1.0 TB', '', ''])
  })
})
