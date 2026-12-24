import { useEffect, useState } from 'react'
import { request, scopeName, type Actor, type Page, type Row, type Stamp } from './api'
import { Modal } from './components/Modal'
import { Button, Empty, Input } from './components/ui'
import { TypeBadge } from './components/memory'
import { Identity } from './components/source'

export const unknown = '升级前写入，未记录'
export function time(at: number, full = false) {
  const date = new Date(at)
  const two = (n: number) => String(n).padStart(2, '0')
  const day = [date.getFullYear(), two(date.getMonth() + 1), two(date.getDate())].join('-')
  const clock = [date.getHours(), date.getMinutes(), date.getSeconds()].map(two).join(':')
  return day + ' ' + (full ? clock : clock.slice(0, 5))
}
function Attribution({ title, stamp, restored }: { title: string; stamp?: Stamp; restored: boolean }) {
  return (
    <div>
      <b className="mr-2">{title}</b>
      {stamp ? (
        <>
          {time(stamp.at, true)}
          <Identity actor={stamp.actor} restored={restored} />
        </>
      ) : (
        unknown
      )}
    </div>
  )
}
type Version = Pick<Row, 'text' | 'topic' | 'revision' | 'category'> & {
  seq: number
  project: string
  session: string
  modified?: Stamp
  restored?: number
}
export function VersionCard({ item, restored }: { item: Version; restored: boolean }) {
  return (
    <section className="previous">
      <b>v{item.revision}</b> · {scopeName(item.project)} · <TypeBadge type={item.category} /> {item.topic}
      <p className="body">{item.text}</p>
      <Attribution title="写入" stamp={item.modified} restored={restored || item.restored != null} />
      {item.restored != null && <small>从备份恢复 · {time(item.restored, true)}</small>}
    </section>
  )
}
export function Detail({ row }: { row: Row }) {
  const restored = row.trace?.restored != null
  const [history, setHistory] = useState<Page<Version>>()
  const [error, setError] = useState('')
  function load(cursor = 0) {
    try {
      const data = request<Page<Version>>({ op: 'history', memory: row.memoryId, cursor })
      setHistory((old) => (cursor && old ? { ...data, items: old.items.concat(data.items) } : data))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }
  useEffect(() => load(), [row.memoryId])
  return (
    <div className="trace-detail">
      <div>
        <TypeBadge type={row.category} /> {row.topic && <> · {row.topic}</>}
        <p className="body">{row.text}</p>
      </div>
      <div className="attribution">
        <Attribution title="创建" stamp={row.trace?.created} restored={restored} />
        <Attribution title="最后修改" stamp={row.trace?.modified} restored={restored} />
        {row.trace?.restored != null && (
          <div>
            从备份恢复 · {time(row.trace.restored, true)}
            <small className="identity">本机无法核实备份中的来源信息。恢复后的修改由本机记录。</small>
          </div>
        )}
        <div>
          <b>保留记录中返回 {row.returns} 次</b>
          {row.lastReturn != null && <> · 最近 {time(row.lastReturn, true)}</>}
        </div>
      </div>
      <h2>历史版本</h2>
      <small>按修改顺序倒序排列，最多保留 12 个旧版本。时间按设备本地时区显示。</small>
      {error && <p role="alert">{error}</p>}
      {history?.items.length === 0 && <p className="hint">没有保留的旧版本</p>}
      {history?.items.map((item) => (
        <VersionCard key={item.seq} item={item} restored={restored} />
      ))}
      {history?.nextCursor && (
        <Button variant="secondary" onClick={() => load(history.nextCursor!)}>
          更早版本
        </Button>
      )}
    </div>
  )
}

const operations = {
  search: '检索事实',
  vectorSearch: '向量检索',
  instructions: '加载常驻规则',
  summary: '读取摘要',
  read: '读取记忆',
  dialogue: '读取关联对话',
}
export type Recall = {
  id: number
  project: string
  at: number
  actor: Actor
  query: string
  operation: keyof typeof operations
  scope: string
  target?: string
  results: { id: number; project: string; revision?: number }[]
}
export function RecallCard({ event }: { event: Recall }) {
  const range =
    event.scope === 'project'
      ? event.target
      : event.scope === 'global'
        ? '全局'
        : event.scope === 'all'
          ? '全部项目与全局'
          : event.project
            ? '当前项目与全局'
            : '全局'
  const dialogue = event.operation === 'dialogue'
  return (
    <article className="recall">
      <div className="recall-title">
        <b>{operations[event.operation]}</b>
        <span>调用项目 · {scopeName(event.project)}</span>
        <time>{time(event.at, true)}</time>
      </div>
      <small className="identity">查询范围 · {range}</small>
      <Identity actor={event.actor} />
      {event.query && <p className="body">{event.query}</p>}
      <div className="returned">
        <small>{dialogue ? '关联记忆（不计次数）' : '返回 ' + event.results.length + ' 条'}</small>
        {event.results.map((hit) => (
          <span key={hit.id}>
            #{hit.id} · {scopeName(hit.project)}
            {hit.revision && ' · v' + hit.revision}
          </span>
        ))}
      </div>
    </article>
  )
}
export function Recalls({ version }: { version: number }) {
  const [project, setProject] = useState('')
  const [page, setPage] = useState<Page<Recall>>()
  const [confirm, setConfirm] = useState(false)
  const [error, setError] = useState('')
  function load(cursor = 0) {
    try {
      const data = request<Page<Recall>>({ op: 'recalls', project: project.trim() || null, cursor })
      setPage((old) => (cursor && old ? { ...data, items: old.items.concat(data.items) } : data))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }
  useEffect(() => {
    setPage(undefined)
    const timer = setTimeout(() => load(), project ? 180 : 0)
    return () => clearTimeout(timer)
  }, [project, version])
  function clear() {
    setConfirm(false)
    try {
      request({ op: 'clearRecalls' })
      load()
    } catch (e) {
      setError((e as Error).message)
    }
  }
  return (
    <>
      <div className="panel box">
        <p>本机最多保留近 30 天的 2,000 次调用。次数只统计仍保留的记录，删除记忆也会移除相关调用。</p>
        <div className="recall-title">
          <Input
            aria-label="按调用项目筛选"
            placeholder="输入完整项目 ID 筛选"
            value={project}
            onChange={(e) => setProject(e.target.value)}
          />
          <Button variant="dangerOutline" onClick={() => setConfirm(true)}>
            清空全部记录
          </Button>
        </div>
      </div>
      {error && <p role="alert">{error}</p>}
      {page && (
        <section className="panel">
          {page.items.map((event) => (
            <RecallCard key={event.id} event={event} />
          ))}
          {!page.items.length && <Empty>没有匹配的召回记录</Empty>}
          {page.nextCursor && (
            <div className="bar">
              <Button variant="secondary" onClick={() => load(page.nextCursor!)}>
                加载更多
              </Button>
            </div>
          )}
        </section>
      )}
      <Modal
        open={confirm}
        onOpenChange={setConfirm}
        title="清空所有项目的召回记录？"
        description="全部返回次数将归零，记忆、对话和历史版本仍会保留。此操作无法撤销。"
      >
        <div className="actions">
          <Button variant="secondary" onClick={() => setConfirm(false)}>
            取消
          </Button>
          <Button variant="danger" onClick={clear}>
            确认清空
          </Button>
        </div>
      </Modal>
    </>
  )
}
