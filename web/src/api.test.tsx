import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, expect, test, vi } from 'vitest'
import { overview, message, request, save, transfer, type Row } from './api'
import { Backup } from './Backup'

afterEach(() => vi.unstubAllGlobals())

test('moves from the original scope and keeps the revision without linking unrelated conversations', () => {
  const execute = vi.fn(() => '{}')
  vi.stubGlobal('Memory', { execute })
  const row: Row = {
    projectId: 'old',
    category: 'fact',
    topic: 'language',
    text: 'original',
    memoryId: 9,
    revision: 2,
    sessionId: 's',
  }
  save(row, { ...row, projectId: '', text: 'changed' })
  expect(execute).toHaveBeenCalledWith(
    'old',
    JSON.stringify({
      op: 'put',
      memoryId: 9,
      expectedRevision: 2,
      category: 'fact',
      text: 'changed',
      topic: 'language',
      destination: '',
    }),
  )
})

test('fetches one distribution page at a time and surfaces service errors', () => {
  const execute = vi
    .fn()
    .mockReturnValueOnce('{"items":["a"],"nextCursor":100}')
    .mockReturnValueOnce('{"items":["b"],"nextCursor":null}')
    .mockReturnValueOnce('{"error":"CONFLICT"}')
  vi.stubGlobal('Memory', { execute })
  const first = overview(0)
  expect(execute).toHaveBeenCalledTimes(1)
  expect(overview(first.nextCursor!).items).toEqual(['b'])
  expect(execute).toHaveBeenLastCalledWith('', JSON.stringify({ op: 'overview', cursor: 100 }))
  expect(() => request({ op: 'put' })).toThrow(/版本冲突/)
})

test('warns before export and passes only the confirmed digest to restore', () => {
  const backup = vi.fn()
  vi.stubGlobal('Memory', { backup })
  const page = renderToStaticMarkup(<Backup busy={false} setBusy={vi.fn()} refresh={vi.fn()} />)
  expect(page).toMatch(/未经加密，包含对话原文.*导出备份/)
  expect(page).not.toContain('确认合并')
  expect(backup).not.toHaveBeenCalled()
  transfer('preview')
  transfer('restore', 'digest')
  expect(backup.mock.calls).toEqual([
    ['preview', ''],
    ['restore', 'digest'],
  ])
  expect(message('BACKUP_CHANGED')).toContain('不一致')
  expect(message('UNKNOWN_RESULT')).toContain('核对')
})
