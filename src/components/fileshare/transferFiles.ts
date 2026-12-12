import type { IconName } from '../../utils/icons'

export function transferIcon(name: string): IconName {
  if (/\.(png|jpg|jpeg|webp|gif|bmp|avif|svg)$/i.test(name)) return 'image'
  if (/\.(mp4|mov|webm|avi|mkv)$/i.test(name)) return 'video'
  if (/\.(flac|wav|mp3|m4a|ogg)$/i.test(name)) return 'audio'
  if (/\.(zip|gz|tar|rar|7z)$/i.test(name)) return 'archive'
  if (/\.(xls|xlsx|csv|numbers)$/i.test(name)) return 'bulletlist'
  if (/\.(json|xml|js|css|ts|py|rs|go|html)$/i.test(name)) return 'code'
  return 'doc'
}

export function previewType(name: string) {
  if (/\.(png|jpe?g|webp|gif|bmp|avif)$/i.test(name)) return 'image'
  if (/\.(txt|md|log|csv|json|xml|js|css|ts|py|rs)$/i.test(name)) return 'text'
  return ''
}

export function fileParts(name: string) {
  const chars = Array.from(name)
  return chars.length > 12 ? [chars.slice(0, -9).join(''), chars.slice(-9).join('')] : [name, '']
}
