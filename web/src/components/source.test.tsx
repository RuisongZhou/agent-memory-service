import { renderToStaticMarkup } from 'react-dom/server'
import { expect, test } from 'vitest'
import type { AppSource } from '../api'
import { SourceOptions, SourceSummary } from './source'

const first: AppSource = {
  kind: 'agent',
  caller: 'agent:first',
  app: { name: '笔记', selfReported: true },
}

test('keeps the category filters and distinguishes callers with identical names', () => {
  const items = [first, { ...first, caller: 'agent:second' }, { ...first, caller: 'agent:old', app: undefined }]
  const options = renderToStaticMarkup(<SourceOptions items={items} value="caller:agent:second" />)
  for (const key of ['agent', 'runtime', 'manager', 'binder', 'restored', 'unknown']) {
    expect(options).toContain('value="' + key + '"')
  }
  expect(options).toContain('value="caller:agent:first">笔记（智能体自报） · agent:first')
  expect(options).toContain('value="caller:agent:second">笔记（智能体自报） · agent:second')
  expect(options).toContain('value="caller:agent:old">agent:old')
})

test('a selected caller remains visible while its page is unloaded', () => {
  const options = renderToStaticMarkup(<SourceOptions items={[first]} value="caller:agent:other" />)
  expect(options).toContain('value="caller:agent:other">agent:other')
})

test('a row uses the name at the time of writing or falls back to its own identifier', () => {
  expect(renderToStaticMarkup(<SourceSummary actor={first} />)).toMatch(/笔记.*智能体自报.*agent:first/)
  const old = renderToStaticMarkup(<SourceSummary actor={{ kind: 'agent', caller: first.caller }} />)
  expect(old).toContain('agent:first')
  expect(old).not.toContain('笔记')
  const actor: AppSource = {
    kind: 'runtime',
    caller: 'android:1',
    app: { packageName: 'example.notes', selfReported: false },
  }
  const imported = { ...actor, app: { ...actor.app!, imported: true } }
  const options = renderToStaticMarkup(<SourceOptions items={[imported]} value="" />)
  expect(options).toContain('来自备份，未经本机核实 · android:1')
  const local = renderToStaticMarkup(<SourceSummary actor={actor} />)
  expect(local).toMatch(/android:1.*example.notes/)
  expect(local).not.toContain('应用显示名')
})
