import { useCallback, useEffect, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { Button, Empty, Input, Select } from './components/ui'
import { Icon } from './components/icons'
import { overview, request, scopeName, type Summary, type Page, type Row } from './api'
import { Backup } from './Backup'
import { Memories } from './Memories'
import { Recalls } from './Trace'
import './index.css'

const pages = [
  ['概览', 'layers', '查看各项目与全局的记忆和对话分布。'],
  ['记忆列表', 'inbox', '按范围和类型筛选，点开记忆可编辑、移动或删除。'],
  ['检索调试', 'search', '按服务实际返回的顺序查看事实和分数。'],
  ['上下文预览', 'folder', '查看实际生效的常驻规则。项目规则优先于同主题的全局规则。'],
  ['对话记录', 'chat', '按项目和会话查看已保存的问答，只读。'],
  ['召回记录', 'history', '只记录服务返回的结果，不代表调用方实际采用。管理界面的调试与预览不计入。'],
  ['备份与恢复', 'backup', '通过系统文件选择器导出或合并本机数据。'],
] as const

function Pager({
  label,
  cursor,
  next,
  change,
}: {
  label: string
  cursor: number
  next: number | null
  change: (cursor: number) => void
}) {
  if (!cursor && !next) return null
  return (
    <div className="tools panel">
      <small>
        {label} · 第 {cursor / 100 + 1} 页
      </small>
      <Button size="sm" variant="secondary" disabled={!cursor} onClick={() => change(cursor - 100)}>
        上一页
      </Button>
      <Button size="sm" variant="secondary" disabled={!next} onClick={() => change(next!)}>
        下一页
      </Button>
    </div>
  )
}
function Overview({ data, open }: { data: Summary; open: (project: string) => void }) {
  const { items: rows, totals } = data
  const stats = [
    ['项目（不含全局）', totals.projects],
    ['事实', totals.facts],
    ['常驻规则', totals.rules],
    ['对话记录', totals.turns],
  ] as const
  return (
    <>
      <div className="stats">
        {stats.map(([label, value]) => (
          <div className="panel" key={label}>
            <small>{label}</small>
            <b>{value}</b>
          </div>
        ))}
      </div>
      <section className="panel">
        <h2 className="bar">项目分布</h2>
        <div className="distribution headings">
          <span>范围</span>
          <span>事实</span>
          <span>常驻规则</span>
          <span>对话</span>
        </div>
        {rows.map((row) => (
          <button key={row.project} className="distribution" onClick={() => open(row.project)}>
            <strong>{scopeName(row.project)}</strong>
            <span>{row.facts}</span>
            <span>{row.rules}</span>
            <span>{row.turns}</span>
          </button>
        ))}
        {!rows.length && <Empty>尚无记忆和对话</Empty>}
      </section>
    </>
  )
}
function Project({ value, items, change }: { value: string; items: string[]; change: (p: string) => void }) {
  return (
    <Select aria-label="项目" value={value} onChange={(e) => change(e.target.value)}>
      {items.map((p) => (
        <option key={p} value={p}>
          {scopeName(p)}
        </option>
      ))}
    </Select>
  )
}

type Search = { items: (Row & { score: number })[]; mode: string }
function Inspect({ projects, debug, version }: { projects: string[]; debug: boolean; version: number }) {
  const [project, setProject] = useState(debug ? projects[0] || '' : '')
  const [query, setQuery] = useState('')
  const [scope, setScope] = useState(project ? 'auto' : 'all')
  const [rows, setRows] = useState<(Row & { score?: number })[]>()
  const [engine, setEngine] = useState('')
  const [error, setError] = useState('')
  function run() {
    try {
      if (debug) {
        const data = request<Search>(
          { op: 'search', query: query.trim(), scope, limit: 20 },
          scope === 'auto' || scope === 'project' ? project : '',
        )
        setRows(data.items)
        setEngine(data.mode)
      } else setRows(request<{ instructions: Row[] }>({ op: 'instructions' }, project).instructions)
      setError('')
    } catch (e) {
      setRows(undefined)
      setError((e as Error).message)
    }
  }
  useEffect(() => {
    setRows(undefined)
    setError('')
    if (!debug) run()
  }, [scope, query, project, version])
  return (
    <>
      <section className="panel tools">
        {debug && (
          <>
            <Input
              className="grow"
              value={query}
              placeholder="输入检索词"
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.nativeEvent.isComposing && query.trim()) run()
              }}
            />
            <Select aria-label="检索范围" value={scope} onChange={(e) => setScope(e.target.value)}>
              <option value="all">全部项目与全局</option>
              <option value="global">仅全局</option>
              {!!projects.length && (
                <>
                  <option value="auto">项目与全局</option>
                  <option value="project">仅项目</option>
                </>
              )}
            </Select>
          </>
        )}
        {(!debug || scope === 'project' || scope === 'auto') && (
          <Project value={project} items={debug ? projects : ['', ...projects]} change={setProject} />
        )}
        {debug && (
          <Button disabled={!query.trim()} onClick={run}>
            <Icon name="search" />
            检索
          </Button>
        )}
      </section>
      {error && <p role="alert">{error}</p>}
      {rows && (
        <section className="panel">
          <h2 className="bar">
            {debug ? engine + ' · ' : '生效规则 · '}
            {rows.length} 条
          </h2>
          {rows.map((item, index) => (
            <article key={item.memoryId}>
              <small className="flex flex-wrap gap-3">
                <span>#{index + 1}</span>
                <span>{scopeName(item.projectId)}</span>
                {item.topic && <span>主题 · {item.topic}</span>}
                {debug && <span>分数 · {item.score}</span>}
              </small>
              <p className="body">{item.text}</p>
            </article>
          ))}
          {!rows.length && <Empty>{debug ? '未检索到事实' : '没有生效的常驻规则'}</Empty>}
        </section>
      )}
    </>
  )
}

type Turn = { id: number; question: string; answer: string; at: number }
function Dialogue({ projects }: { projects: string[] }) {
  const [project, setProject] = useState(projects[0])
  const [sessions, setSessions] = useState<Page<{ session: string; count: number }>>()
  const [cursor, setCursor] = useState(0)
  const [session, setSession] = useState('')
  const [error, setError] = useState('')
  const [page, setPage] = useState<Page<Turn>>()
  useEffect(() => {
    if (project === undefined) return
    try {
      const data = request<Page<{ session: string; count: number }>>({ op: 'sessions', project, cursor })
      setSessions(data)
      setSession(data.items[0]?.session || '')
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }, [project, cursor])
  function load(cursor = 0) {
    try {
      const data = request<Page<Turn>>({ op: 'turns', project, session, cursor })
      setPage((old) => (cursor && old ? { ...data, items: old.items.concat(data.items) } : data))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }
  useEffect(() => {
    if (session) load()
  }, [session, project])
  if (!projects.length) return <Empty>当前项目列表中没有对话</Empty>
  return (
    <>
      <section className="panel tools">
        <Project
          items={projects}
          value={project}
          change={(p) => {
            setSession('')
            setSessions(undefined)
            setCursor(0)
            setPage(undefined)
            setProject(p)
          }}
        />
        <Select
          aria-label="会话"
          value={session}
          className="grow"
          onChange={(e) => {
            setPage(undefined)
            setSession(e.target.value)
          }}
        >
          {sessions?.items.map((s) => (
            <option key={s.session} value={s.session}>
              {s.session}（{s.count} 条）
            </option>
          ))}
        </Select>
      </section>
      {error && <p role="alert">{error}</p>}
      {sessions && (
        <Pager
          label="会话"
          cursor={cursor}
          next={sessions.nextCursor}
          change={(value) => {
            setPage(undefined)
            setSession('')
            setCursor(value)
          }}
        />
      )}
      {page && (
        <section className="panel">
          {page.items.map((turn) => (
            <article key={turn.id}>
              <small>{new Date(turn.at * 1000).toLocaleString()}</small>
              <p className="body">
                <b>用户 · </b>
                {turn.question}
              </p>
              <p className="body">
                <b>回答 · </b>
                {turn.answer}
              </p>
            </article>
          ))}
          {page.nextCursor && (
            <div className="bar">
              <Button variant="secondary" onClick={() => load(page.nextCursor!)}>
                加载更多
              </Button>
            </div>
          )}
        </section>
      )}
    </>
  )
}

function Manager() {
  const [active, setActive] = useState(0)
  const [data, setData] = useState<Summary>()
  const [cursor, setCursor] = useState(0)
  const [project, setProject] = useState('*')
  const [version, setVersion] = useState(0)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const refresh = useCallback(() => {
    try {
      const result = overview(cursor)
      if (cursor && !result.items.length) {
        setCursor(0)
        return
      }
      setData(result)
      setError('')
      setVersion((v) => v + 1)
      setProject((p) => (p && !result.items.some((row) => row.project === p) ? '*' : p))
    } catch (e) {
      setError((e as Error).message)
    }
  }, [cursor])
  useEffect(refresh, [refresh])
  const rows = data?.items
  const projects = rows?.map((r) => r.project).filter(Boolean) ?? []
  return (
    <>
      <header>
        <Icon name="layers" className="size-5" />
        记忆管理
        <button disabled={busy} onClick={refresh}>
          <Icon name="refresh" />
          刷新
        </button>
      </header>
      <div className="layout">
        <nav aria-label="主导航">
          {pages.map(([title, icon], index) => (
            <button
              key={title}
              disabled={busy}
              aria-current={active === index ? 'page' : undefined}
              onClick={() => {
                setActive(index)
                refresh()
                window.scrollTo(0, 0)
              }}
            >
              <Icon name={icon} />
              {title}
            </button>
          ))}
        </nav>
        <main>
          <div>
            <h1>{pages[active][0]}</h1>
            <p className="hint">{pages[active][2]}</p>
          </div>
          {error && <p role="alert">{error}</p>}
          {data && rows && (
            <>
              {active < 5 && <Pager label="项目" cursor={cursor} next={data.nextCursor} change={setCursor} />}
              {active === 0 && (
                <Overview
                  data={data}
                  open={(p) => {
                    setProject(p)
                    setActive(1)
                    window.scrollTo(0, 0)
                  }}
                />
              )}
              {active === 1 && (
                <Memories
                  projects={projects}
                  project={project}
                  choose={setProject}
                  refresh={refresh}
                  version={version}
                />
              )}
              {(active === 2 || active === 3) && (
                <Inspect
                  key={active + '-' + version}
                  debug={active === 2}
                  projects={projects}
                  version={version}
                />
              )}
              {active === 4 && (
                <Dialogue key={version} projects={rows.filter((r) => r.turns).map((r) => r.project)} />
              )}
              {active === 5 && <Recalls version={version} />}
              {active === 6 && <Backup busy={busy} setBusy={setBusy} refresh={refresh} />}
            </>
          )}
        </main>
      </div>
    </>
  )
}
createRoot(document.getElementById('root')!).render(<Manager />)
