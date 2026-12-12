import { useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { Button, Empty, Input, SearchInput, Select, Textarea } from './components/ui'
import { Icon } from './components/icons'
import { TypeBadge } from './components/memory'
import { Modal } from './components/Modal'
import './index.css'

declare const Memory: { execute(project: string, request: string): string }
type Row = { memoryId: number; category: 'fact' | 'instruction'; text: string; topic: string; revision: number }
type Page = { items: Row[]; nextCursor: number | null }
const blank: Row = { memoryId: 0, revision: 0, category: 'fact', text: '', topic: '' }

function request(project: string, body: object) {
  const result = JSON.parse(Memory.execute(project, JSON.stringify(body)))
  if (result.error === 'CONFLICT') throw new Error('版本冲突或内容重复。请保留草稿，关闭后刷新列表。')
  if (result.error === 'INVALID') throw new Error('请检查项目 ID 或内容长度。')
  if (result.error) throw new Error('无法读取或保存记忆，请检查服务后重试。')
  return result
}

function Manager() {
  const [project, setProject] = useState('')
  const [projects, setProjects] = useState<string[]>([])
  const [name, setName] = useState('')
  const [query, setQuery] = useState('')
  const [page, setPage] = useState<Page>({ items: [], nextCursor: null })
  const [refresh, setRefresh] = useState(0)
  const [draft, setDraft] = useState(blank)
  const [dialog, setDialog] = useState<'project' | 'edit' | 'delete' | null>(null)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')

  function load(cursor = 0) {
    try {
      const r: Page = request(project, { op: 'browse', query: query.trim(), cursor, limit: 20 })
      setPage(old => cursor ? { ...r, items: old.items.concat(r.items) } : r)
      setError('')
    } catch (e) { setError((e as Error).message) }
  }
  useEffect(() => {
    setPage({ items: [], nextCursor: null })
    const timer = setTimeout(() => load(), query ? 180 : 0)
    return () => clearTimeout(timer)
  }, [project, query, refresh])

  function choose(p: string) {
    setProject(p)
    setQuery('')
    setError('')
    setNotice('')
    setDialog(null)
  }
  function submit() {
    try {
      if (dialog === 'project') {
        const p = name.trim()
        if (!/^[a-zA-Z0-9_.:-]{1,128}$/.test(p) || p === '.' || p === '..') throw new Error('请输入有效的项目 ID。')
        choose(p)
        return
      }
      const { memoryId, revision: expectedRevision, category, text, topic } = draft
      const r = request(project, dialog === 'delete'
        ? { op: 'delete', memoryId, expectedRevision }
        : { op: 'put', memoryId, expectedRevision, category, text, topic })
      setNotice(r.duplicate ? '该记忆已存在' : dialog === 'delete' ? '已删除' : '已保存')
      setQuery('')
      setDialog(null)
      setRefresh(n => n + 1)
    } catch (e) { setError((e as Error).message) }
  }
  function edit(row: Row) {
    setDraft(row)
    setError('')
    setDialog('edit')
  }
  const warning = error && <p role="alert" className="my-3 text-sm text-red-700">{error}</p>
  const scope = project || '全局'
  return <main className="mx-auto max-w-3xl space-y-4 px-4 py-6">
    <header className="flex items-center gap-3">
      <span className="rounded-xl bg-brand-600 p-2.5 text-white"><Icon name="layers" className="size-5" /></span>
      <h1 className="flex-1 text-xl font-semibold">记忆管理</h1>
      <Button onClick={() => edit(blank)}><Icon name="plus" />新增</Button>
    </header>
    <div className="flex gap-2">
      <Button variant={project ? 'secondary' : 'primary'} onClick={() => choose('')}>全局</Button>
      <Button className="min-w-0 !shrink" variant={project ? 'primary' : 'secondary'} onClick={() => {
        setName(project)
        setError('')
        setDialog('project')
        try { setProjects(request('', { op: 'projects' }).projects) }
        catch (e) { setError((e as Error).message) }
      }}><Icon name="folder" /><span className="truncate">{project || '选择项目'}</span></Button>
      <Button className="ml-auto" variant="ghost" aria-label="刷新" onClick={() => { setNotice(''); setRefresh(n => n + 1) }}><Icon name="refresh" /></Button>
    </div>
    <SearchInput value={query} onValueChange={s => { setQuery(s); setNotice('') }} placeholder="搜索当前范围的正文" />
    {!dialog && warning}
    {notice && <p role="status" className="text-sm text-brand-700">{notice}</p>}
    <section className="divide-y divide-zinc-100 overflow-hidden rounded-xl border border-zinc-200 bg-white shadow-xs">
      {page.items.map(row => <button key={row.memoryId} onClick={() => edit(row)}
        className="block w-full space-y-2 p-4 text-left hover:bg-brand-50">
        <span className="flex items-center gap-2 text-xs text-zinc-500">
          <TypeBadge type={row.category} />版本 {row.revision}
          <Icon name="arrowRight" className="ml-auto size-4" />
        </span>
        <span className="line-clamp-3 whitespace-pre-wrap break-all text-[15px] leading-6">{row.text}</span>
      </button>)}
      {!page.items.length && !error && <Empty>{query ? '没有匹配的记忆' : '这里还没有记忆，点击「新增」开始记录。'}</Empty>}
    </section>
    {page.nextCursor && <Button variant="secondary" onClick={() => load(page.nextCursor!)}>加载更多</Button>}
    <Modal open={!!dialog} onOpenChange={open => { if (!open) { setDialog(null); setError('') } }}
      title={dialog === 'project' ? '选择项目' : dialog === 'delete' ? '确认删除这条记忆？' : draft.memoryId ? '记忆详情' : '新增记忆'}
      description={dialog === 'project' ? '输入项目 ID，或选择已有项目。' : scope + (draft.memoryId ? ' · 版本 ' + draft.revision : '')}>
      {dialog === 'project' ? <div className="space-y-3">
        <Input className="w-full" placeholder="项目 ID" value={name} onChange={e => setName(e.target.value)} />
        {projects.map(p => <Button key={p} variant="secondary" className="mr-2 max-w-full" onClick={() => choose(p)}><span className="truncate">{p}</span></Button>)}
      </div> : dialog === 'delete' ? <p className="break-all">{draft.text}</p> :
        <div className="space-y-3">
          <Select aria-label="类型" value={draft.category} onChange={e => setDraft({ ...draft, category: e.target.value as Row['category'] })}>
            <option value="fact">事实</option><option value="instruction">常驻规则</option>
          </Select>
          <Textarea value={draft.text} placeholder="输入记忆内容" onChange={e => setDraft({ ...draft, text: e.target.value })} />
          {draft.topic && <p className="break-all text-xs text-zinc-500">主题 · {draft.topic}</p>}
        </div>}
      {warning}
      <div className="mt-5 flex justify-end gap-2">
        {dialog === 'edit' && !!draft.memoryId && <Button className="mr-auto" variant="dangerOutline" onClick={() => setDialog('delete')}>删除</Button>}
        <Button variant="secondary" onClick={() => { setDialog(dialog === 'delete' ? 'edit' : null); setError('') }}>取消</Button>
        <Button variant={dialog === 'delete' ? 'danger' : 'primary'} disabled={dialog === 'edit' && !draft.text.trim()} onClick={submit}>
          {dialog === 'project' ? '进入' : dialog === 'delete' ? '确认删除' : '保存'}
        </Button>
      </div>
    </Modal>
  </main>
}
createRoot(document.getElementById('root')!).render(<Manager />)
