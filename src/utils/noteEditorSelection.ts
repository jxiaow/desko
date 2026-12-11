export interface NoteEditorSelection {
  body?: Record<string, unknown>
  titleInHeading?: boolean
  title?: {
    start: number
    end: number
    direction: 'forward' | 'backward' | 'none'
  }
}
