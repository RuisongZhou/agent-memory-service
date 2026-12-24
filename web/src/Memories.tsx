import { useEffect, useState } from 'react'
import { request, save, scopeName, type Page, type Row } from './api'
import { Button, Empty, Input, SearchInput, Select, Textarea } from './components/ui'
import { Icon } from './components/icons'
import { TypeBadge } from './components/memory'
import { Modal } from './components/Modal'

function Editor({ row, projects, close }: { row: Row; projects: string[]; close: (notice?: string) => void }) {
  const [draft, setDraft] = useState(row)
  const [remove, setRemove] = useState(false)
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
      title={remove ? '确认删除这条记忆？' : row.memoryId ? '记忆详情' : '新增记忆'}
      description={
        row.memoryId ? (
          <span className="break-all">
            {scopeName(row.projectId)} · #{row.memoryId} · 版本 {row.revision}
            <br />
            会话 · {row.sessionId}
          </span>
        ) : (
          '选择保存范围和类型。'
        )
      }
    >
      {remove ? (
        <p className="body">{row.text}</p>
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
          取消
        </Button>
        <Button
          disabled={!remove && (!draft.text.trim() || (custom && !draft.projectId))}
          variant={remove ? 'danger' : 'primary'}
          onClick={submit}
        >
          {remove ? '确认删除' : '保存'}
        </Button>
      </div>
    </Modal>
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
  }, [project, category, query, version])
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
        <Select aria-label="项目范围" value={project} onChange={(e) => choose(e.target.value)}>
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
            <span>正文</span>
            <span>类型</span>
            <span>范围</span>
            <span>主题</span>
            <span>版本</span>
          </div>
          {page.items.map((item) => (
            <button className="record" key={item.memoryId} onClick={() => setRow(item)}>
              <strong>{item.text}</strong>
              <span>
                <TypeBadge type={item.category} />
              </span>
              <span>{scopeName(item.projectId)}</span>
              <span>{item.topic}</span>
              <span>v{item.revision}</span>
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
