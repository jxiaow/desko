import { beforeEach, expect, it, vi } from 'vitest'
import { disk, type GuestScan, type Preview } from '../../services/api/disk'
import { coveredPaths, guestChoices, keyFor, reviewFolders, runCleanup } from './cleanupPlan'

vi.mock('../../services/api/disk', async importOriginal => ({
  ...await importOriginal<typeof import('../../services/api/disk')>(),
  disk: vi.fn(),
}))

const preview: Preview = {
  token:'snapshot', root:{children:[],count:0,direct:0,total:0}, items:[], history:[], large:[],
}
const ubuntu: GuestScan = {
  name:'Ubuntu', path:'C:\\u\\ext4.vhdx', canTrim:true,
  report:{root:false,used:16,rows:[{label:'/var/tmp',count:1,bytes:7,total:12,skipped:0}]},
}
beforeEach(()=>vi.mocked(disk).mockReset())

it('includes only known, unignored folders, with case-insensitive path boundaries',()=>{
  const folder = {path:'C:\\Temp\\abc',id:1,bytes:12,count:2,installer:true}
  expect(reviewFolders([folder],['C:\\Temp\\abc\\notes'])).toEqual([])
  expect(reviewFolders([{...folder,installer:false}],[])).toEqual([])
  const covered = coveredPaths([folder])
  expect(covered('C:\\TEMP\\abc\\data\\test.tmp')).toBe(true)
  expect(covered('C:\\TEMP\\abcd\\test.tmp')).toBe(false)
})

it('does not plan a Linux deletion for a root or unreadable guest',()=>{
  const keys = [keyFor('Ubuntu','/var/tmp'),keyFor('Ubuntu','trim')]
  expect(guestChoices([{...ubuntu,canTrim:false,report:null}],keys)).toEqual([])
  expect(guestChoices([{...ubuntu,report:{...ubuntu.report!,root:true}}],keys))
    .toMatchObject([{scopes:[],bytes:0,trim:true}])
})

it('supports guest-only cleanup, finishes all cache steps before stopping any distro',async()=>{
  const guests = guestChoices([ubuntu,{...ubuntu,name:'Debian'}],[
    keyFor('Ubuntu','trim'),keyFor('Debian','/var/tmp'),keyFor('Ubuntu','/var/tmp'),
  ])
  const cleaned = {...ubuntu,report:{...ubuntu.report!,rows:[]}}
  const compacted = {...cleaned,canTrim:false,bytes:13}
  const debian = {...cleaned,name:'Debian'}
  vi.mocked(disk).mockResolvedValueOnce({removed:1,skipped:0,stale:0,guest:cleaned})
    .mockResolvedValueOnce({removed:1,skipped:0,stale:0,guest:debian})
    .mockResolvedValueOnce({before:100,after:13,guest:compacted})
  const items = [{path:'keep.tmp',bytes:42,kind:'临时文件'}]
  const other = {...ubuntu,name:'Alpine'}
  const result = await runCleanup({preview:{...preview,items,guests:[...guests.map(g=>g.guest),other]},indices:[],folders:[],guests,update:vi.fn()})
  expect(result.preview.items).toEqual(items)
  expect(result.preview.guests).toEqual([compacted,debian,other])
  expect(vi.mocked(disk).mock.calls).toEqual([
    ['cleanGuest',{token:'snapshot',distro:'Ubuntu',scopes:['/var/tmp']}],
    ['cleanGuest',{token:'snapshot',distro:'Debian',scopes:['/var/tmp']}],
    ['compactGuest',{token:'snapshot',distro:'Ubuntu'}],
  ])
  expect(result.failures).toEqual([])
  expect(result.steps.every(step=>step.state==='done')).toBe(true)
  expect(result.removedBytes).toBe(0)
})

it('disables only stale Linux scopes and preserves the latest report if compression fails',async()=>{
  const keys = [keyFor('Ubuntu','/var/tmp'),keyFor('Ubuntu','trim')]
  const guests = guestChoices([ubuntu],keys)
  const row = ubuntu.report!.rows[0]
  const updated = {...ubuntu,report:{...ubuntu.report!,rows:[{...row,stale:true},{...row,label:'~/.cache'}]}}
  vi.mocked(disk).mockResolvedValueOnce({removed:0,skipped:0,stale:1,guest:updated})
    .mockRejectedValueOnce(new Error('busy'))
  const result = await runCleanup({preview:{...preview,guests:[ubuntu]},indices:[],folders:[],guests,update:vi.fn()})
  expect(result.steps.map(s=>s.state)).toEqual(['warning','warning'])
  expect(guestChoices(result.preview.guests!,[...keys,keyFor('Ubuntu','~/.cache')]))
    .toMatchObject([{scopes:['~/.cache'],trim:false}])
})
