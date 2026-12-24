import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, expect, test, vi } from 'vitest'
import { overview, message, request, save, sources, transfer, type AppSource, type Row } from './api'
import { Backup } from './Backup'
import { Detail, RecallCard, VersionCard, type Recall } from './Trace'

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

test('requests source pages for all, global and individual projects without mixing their scopes', () => {
  const execute = vi
    .fn()
    .mockReturnValueOnce('{"items":[],"nextCursor":100}')
    .mockReturnValue('{"items":[],"nextCursor":null}')
  vi.stubGlobal('Memory', { execute })
  const first = sources('*', 0)
  sources('*', first.nextCursor!)
  sources('', 0)
  sources('demo', 0)
  expect(execute.mock.calls.map(([, body]) => JSON.parse(body))).toEqual([
    { op: 'sources', project: null, cursor: 0 },
    { op: 'sources', project: null, cursor: 100 },
    { op: 'sources', project: '', cursor: 0 },
    { op: 'sources', project: 'demo', cursor: 0 },
  ])
})

test('warns before export and passes only the confirmed digest to restore', () => {
  const backup = vi.fn()
  vi.stubGlobal('Memory', { backup })
  const page = renderToStaticMarkup(<Backup busy={false} setBusy={vi.fn()} refresh={vi.fn()} />)
  expect(page).toMatch(/未经加密，包含对话原文.*导出备份/)
  expect(page).toContain('不包含召回记录和次数')
  expect(page).toContain('v1、v2 和 v3')
  expect(page).toContain('无法核实备份中的应用名、包名和来源标识')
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

test('old records do not invent dates and merged rows distinguish the original author', () => {
  const row: Row = {
    memoryId: 3,
    category: 'fact',
    projectId: 'a',
    revision: 1,
    topic: '',
    text: 'first',
    returns: 0,
  }
  const old = renderToStaticMarkup(<Detail row={row} />)
  expect(old).toContain('升级前写入，未记录')
  expect(old).not.toContain('1970')
  const actor = { kind: 'agent' as const, caller: 'agent:demo', session: 'saved' }
  const stamp = { at: 1700000000000, actor }
  const restored = renderToStaticMarkup(
    <Detail row={{ ...row, trace: { created: stamp, modified: stamp, restored: 1800000000000 } }} />,
  )
  expect(restored).toContain('从备份恢复')
  expect(restored).toContain('智能体 · agent:demo')
  expect(restored).toContain('保留记录中返回 0 次')
})

test('details and versions show their own names and never vouch for identities from a backup', () => {
  const actor: AppSource = {
    kind: 'agent',
    caller: 'agent:demo',
    app: { name: '旧名', selfReported: true, packageName: 'example.notes' },
  }
  const created = { at: 1000, actor }
  const modified = { at: 2000, actor: { ...actor, app: { name: '新名', selfReported: true } } }
  const row: Row = {
    memoryId: 1,
    projectId: '',
    category: 'fact',
    topic: '',
    text: 'current',
    revision: 2,
    trace: { created, modified },
  }
  const item = {
    seq: 1,
    project: '',
    session: 's',
    category: row.category,
    topic: '',
    text: 'previous',
    revision: 1,
    modified: created,
  }
  const detail = renderToStaticMarkup(<Detail row={row} />)
  expect(detail).toMatch(/创建.*旧名.*智能体自报.*系统核实的包名.*example.notes.*最后修改.*新名/)
  const history = renderToStaticMarkup(<VersionCard item={item} />)
  expect(history).toMatch(/旧名.*agent:demo/)
  expect(history).not.toContain('新名')
  const imported = { ...created, actor: { ...actor, app: { ...actor.app!, imported: true } } }
  const restored = renderToStaticMarkup(
    <Detail row={{ ...row, trace: { created: imported, modified: imported, restored: 3000 } }} />,
  )
  expect(restored).toContain('无法核实备份中的来源信息')
  expect(restored).toContain('example.notes')
  expect(restored).not.toContain('系统核实')
  expect(renderToStaticMarkup(<VersionCard item={{ ...item, modified: imported }} />)).not.toContain('系统核实')
  const edited = renderToStaticMarkup(
    <Detail row={{ ...row, trace: { created: imported, modified: { ...created, at: 4000 }, restored: 3000 } }} />,
  )
  expect(edited).toMatch(/创建.*来自备份.*备份中的包名.*最后修改.*系统核实的包名/)
})

test('recall cards escape the query and keep returned order', () => {
  const event: Recall = {
    id: 1,
    at: 1700000000000,
    actor: { kind: 'runtime', caller: 'guest:1' },
    project: 'a',
    operation: 'search',
    query: '<b>test</b>',
    scope: 'auto',
    results: [
      { id: 5, project: 'a' },
      { id: 3, project: '' },
    ],
  }
  const card = renderToStaticMarkup(<RecallCard event={event} />)
  expect(card).toContain('&lt;b&gt;test&lt;/b&gt;')
  expect(card).toMatch(/返回 2 条.*#5.*#3/)
  expect(card).toContain('guest:1')
  const actor: AppSource = {
    kind: 'runtime',
    caller: 'android:1',
    session: 's',
    app: { name: '随手记', packageName: 'example.notes', selfReported: false },
  }
  const local = renderToStaticMarkup(<RecallCard event={{ ...event, actor }} />)
  expect(local).toMatch(/随手记.*应用显示名.*系统核实的包名.*example.notes.*android:1.*会话 s/)
  expect(local).not.toContain('智能体自报')
  expect(renderToStaticMarkup(<RecallCard event={{ ...event, operation: 'dialogue' }} />)).toContain(
    '不计次数',
  )
})
