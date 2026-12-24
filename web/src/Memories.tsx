import { useEffect, useState } from 'react'
import { request, save, scopeName, sources, type AppSource, type Page, type Row } from './api'
import { Button, Empty, Input, SearchInput, Select, Textarea } from './components/ui'
import { Icon } from './components/icons'
import { TypeBadge } from './components/memory'
import { Modal } from './components/Modal'
import { SourceOptions, SourceSummary } from './components/source'
import { Detail, time, unknown } from './Trace'

function Editor({
  row,
  projects,
  close,
}: {
  row: Row
  projects: string[]
  close: (notice?: string) => void
}) {
  const [draft, setDraft] = useState(row)
  const [remove, setRemove] = useState(false)
  const [editing, setEditing] = useState(!row.memoryId)
  const [error, setError] = useState('')
  const [custom, setCustom] = useState(false)
  function submit() {
    try {
      if (remove) {
        request({ op: 'delete', memoryId: row.memoryId, expectedRevision: row.revision }, row.projectId)
        close('已删除记忆。')
      } else {
        const result = save(row, draft)
        close(result.duplicate ? '该范围已有相同内容。' : '已保存到' + scopeName(draft.projectId) + '。')
      }
    } catch (e) {
      setError((e as Error).message)
    }
  }
  return (
    <Modal
      open
      onOpenChange={() => close()}
      title={remove ? '确认删除这条记忆？' : !row.memoryId ? '新增记忆' : editing ? '编辑记忆' : '记忆详情'}
      description={
        row.memoryId ? (
          <span className="break-all">
            {scopeName(row.projectId)} · #{row.memoryId} · 版本 {row.revision}
            <br />
            关联对话的会话 · {row.sessionId}
          </span>
        ) : (
          '选择保存范围和类型。'
        )
      }
    >
      {remove ? (
        <>
          <p className="body">{row.text}</p>
          <p className="warning">旧版本及包含该记忆的召回记录也会删除。</p>
        </>
      ) : !editing ? (
        <Detail row={row} />
      ) : (
        <div className="fields">
          <label>
            保存到
            <Select
              value={custom ? '*' : draft.projectId}
              onChange={(e) => {
                const value = e.target.value
                setCustom(value === '*')
                setDraft({ ...draft, projectId: value === '*' ? '' : value })
              }}
            >
              <option value="">全局</option>
              {row.projectId && !projects.includes(row.projectId) && <option>{row.projectId}</option>}
              {projects.map((p) => (
                <option key={p}>{p}</option>
              ))}
              <option value="*">输入项目 ID</option>
            </Select>
          </label>
          {row.memoryId > 0 && draft.projectId !== row.projectId && (
            <small>移动后会使用新会话。原对话仍保留在原范围。</small>
          )}
          {custom && (
            <Input
              aria-label="项目 ID"
              placeholder="项目 ID"
              value={draft.projectId}
              onChange={(e) => setDraft({ ...draft, projectId: e.target.value })}
            />
          )}
          <label>
            类型
            <Select
              value={draft.category}
              onChange={(e) => setDraft({ ...draft, category: e.target.value as Row['category'] })}
            >
              <option value="fact">事实</option>
              <option value="instruction">常驻规则</option>
            </Select>
          </label>
          <label>
            主题（可选）
            <Input
              value={draft.topic}
              placeholder="如 writing-style"
              onChange={(e) => setDraft({ ...draft, topic: e.target.value })}
            />
          </label>
          <small>项目和主题支持字母、数字、下划线、短横线、点和冒号，最多 128 字节。</small>
          <label>
            正文
            <Textarea
              rows={5}
              value={draft.text}
              placeholder="输入记忆内容"
              onChange={(e) => setDraft({ ...draft, text: e.target.value })}
            />
          </label>
          <small>{new TextEncoder().encode(draft.text).length} / 4096 字节</small>
        </div>
      )}
      {error && <p role="alert">{error}</p>}
      <div className="actions">
        {!remove && !!row.memoryId && (
          <Button
            variant="dangerOutline"
            className="mr-auto"
            onClick={() => {
              setError('')
              setRemove(true)
            }}
          >
            删除
          </Button>
        )}
        <Button
          variant="secondary"
          onClick={() => {
            if (remove) {
              setRemove(false)
              setError('')
            } else close()
          }}
        >
          {remove || editing ? '取消' : '关闭详情'}
        </Button>
        {!remove && !editing ? (
          <Button onClick={() => setEditing(true)}>编辑</Button>
        ) : (
          <Button
            disabled={!remove && (!draft.text.trim() || (custom && !draft.projectId))}
            variant={remove ? 'danger' : 'primary'}
            onClick={submit}
          >
            {remove ? '确认删除' : '保存'}
          </Button>
        )}
      </div>
    </Modal>
  )
}

function SourceFilter({
  project,
  value,
  change,
}: {
  project: string
  value: string
  change: (value: string) => void
}) {
  const [page, setPage] = useState<Page<AppSource>>()
  const [error, setError] = useState('')
  function load(cursor = 0) {
    try {
      const data = sources(project, cursor)
      setPage((old) => (cursor && old ? { ...data, items: old.items.concat(data.items) } : data))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }
  useEffect(() => load(), [project])
  return (
    <>
      <Select aria-label="最后写入来源" value={value} onChange={(e) => change(e.target.value)}>
        <SourceOptions items={page?.items ?? []} value={value} />
      </Select>
      {page?.nextCursor && (
        <Button variant="secondary" onClick={() => load(page.nextCursor!)}>
          加载更多来源
        </Button>
      )}
      {error && <span role="alert">读取来源失败。{error}</span>}
    </>
  )
}

export function Memories({
  project,
  projects,
  choose,
  refresh,
  version,
}: {
  project: string
  projects: string[]
  choose: (value: string) => void
  refresh: () => void
  version: number
}) {
  const [category, setCategory] = useState('')
  const [source, setSource] = useState('')
  const [recent, setRecent] = useState(true)
  const [query, setQuery] = useState('')
  const [row, setRow] = useState<Row>()
  const [page, setPage] = useState<Page<Row>>()
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  function load(cursor = 0) {
    try {
      const data = request<Page<Row>>({
        op: 'list',
        project: project === '*' ? null : project,
        category: category || null,
        source: source || null,
        recent,
        before: recent && cursor && page ? page.items[page.items.length - 1].trace?.modified?.at : undefined,
        query: query.trim(),
        cursor,
      })
      setPage((old) => (cursor && old ? { ...data, items: old.items.concat(data.items) } : data))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }
  useEffect(() => {
    setPage(undefined)
    const timer = setTimeout(() => load(), query ? 180 : 0)
    return () => clearTimeout(timer)
  }, [project, category, query, source, recent, version])
  return (
    <>
      <section className="panel tools">
        <SearchInput
          aria-label="搜索正文"
          placeholder="搜索记忆正文"
          className="grow min-w-0"
          value={query}
          onValueChange={setQuery}
        />
        <Select
          aria-label="项目范围"
          value={project}
          onChange={(e) => {
            if (source.startsWith('caller:')) setSource('')
            choose(e.target.value)
          }}
        >
          <option value="*">全部项目与全局</option>
          <option value="">仅全局</option>
          {projects.map((p) => (
            <option key={p}>{p}</option>
          ))}
        </Select>
        <Select aria-label="类型" value={category} onChange={(e) => setCategory(e.target.value)}>
          <option value="">全部类型</option>
          <option value="fact">事实</option>
          <option value="instruction">常驻规则</option>
        </Select>
        <SourceFilter key={version + '-' + project} project={project} value={source} change={setSource} />
        <Select
          aria-label="排序"
          value={recent ? 'recent' : 'id'}
          onChange={(e) => setRecent(e.target.value === 'recent')}
        >
          <option value="recent">最近写入</option>
          <option value="id">按编号</option>
        </Select>
        <Button
          onClick={() =>
            setRow({
              memoryId: 0,
              revision: 0,
              text: '',
              topic: '',
              projectId: project === '*' ? '' : project,
              category: category === 'instruction' ? 'instruction' : 'fact',
            })
          }
        >
          <Icon name="plus" />
          新增
        </Button>
        {source.startsWith('caller:') && (
          <small className="w-full">
            按来源标识 <bdi>{source.slice('caller:'.length)}</bdi> 筛选。同一来源改名前的记忆也会显示。备份中的来源信息未经本机核实。
          </small>
        )}
      </section>
      {error && <p role="alert">{error}</p>}
      {notice && <p role="status">{notice}</p>}
      {page && (
        <section className="panel">
          <h2 className="bar">
            {page.nextCursor ? '已加载 ' : '共 '}
            {page.items.length} 条记忆
          </h2>
          <div className="record headings">
            <span>记忆与主题</span>
            <span>类型与范围</span>
            <span>最后写入来源</span>
            <span>时间</span>
            <span>保留记录中返回</span>
          </div>
          {page.items.map((item) => (
            <button className="record" key={item.memoryId} onClick={() => setRow(item)}>
              <div>
                <strong>{item.text}</strong>
                <small>
                  #{item.memoryId} · v{item.revision} {item.topic}
                </small>
              </div>
              <div>
                <TypeBadge type={item.category} />
                <small>{scopeName(item.projectId)}</small>
              </div>
              <div>
                {item.trace?.modified ? <SourceSummary actor={item.trace.modified.actor} /> : '未记录'}
                {item.trace?.restored != null && <small>从备份恢复</small>}
              </div>
              <div>
                {item.trace?.modified ? (
                  <>
                    修改 {time(item.trace.modified.at)}
                    <small>{item.trace.created ? '创建 ' + time(item.trace.created.at) : unknown}</small>
                  </>
                ) : (
                  unknown
                )}
              </div>
              <div>
                返回 {item.returns} 次{item.lastReturn != null && <small>{time(item.lastReturn)}</small>}
              </div>
            </button>
          ))}
          {!page.items.length && <Empty>当前范围没有匹配的记忆</Empty>}
          {page.nextCursor && (
            <div className="bar">
              <Button variant="secondary" onClick={() => load(page.nextCursor!)}>
                加载更多
              </Button>
            </div>
          )}
        </section>
      )}
      {row && (
        <Editor
          row={row}
          projects={projects}
          close={(msg) => {
            setRow(undefined)
            if (msg) {
              setNotice(msg)
              refresh()
            }
          }}
        />
      )}
    </>
  )
}
