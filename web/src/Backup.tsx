import { useEffect, useState } from 'react'
import { message, transfer, type Preview, type Transfer } from './api'
import { Button } from './components/ui'
import { Modal } from './components/Modal'

export function Backup({
  busy,
  setBusy,
  refresh,
}: {
  busy: boolean
  setBusy: (value: boolean) => void
  refresh: () => void
}) {
  const [preview, setPreview] = useState<Preview>()
  const [result, setResult] = useState<Transfer>()
  useEffect(() => {
    window.onBackup = (data) => {
      setBusy(false)
      if ('digest' in data) setPreview(data)
      else setResult(data)
      if ('added' in data) refresh()
    }
    return () => {
      delete window.onBackup
    }
  }, [refresh, setBusy])
  function start(operation: 'export' | 'preview' | 'restore') {
    setBusy(true)
    setResult(undefined)
    setPreview(undefined)
    transfer(operation, preview?.digest)
  }
  return (
    <>
      <section className="panel box">
        <h2>导出记忆与对话</h2>
        <p>包含所有项目与全局的记忆、写入时间和来源、历史版本、关联向量及对话。不包含召回记录和次数。</p>
        <p className="hint">文件上限 32 MiB。记忆、历史版本和对话合计最多 10 万条，超限将停止导出。</p>
        <p className="warning">文件未经加密，包含对话原文。请妥善保管，避免存入共享位置。</p>
        <Button disabled={busy} onClick={() => start('export')}>
          导出备份
        </Button>
      </section>
      <section className="panel box">
        <h2>从备份合并</h2>
        <p>兼容 0.2.0 的备份。已有记忆保留本机版本，只有新增记忆会带入历史。旧备份没有原始写入时间和来源。</p>
        <Button variant="secondary" disabled={busy} onClick={() => start('preview')}>
          选择备份文件
        </Button>
      </section>
      {busy && <p role="status">正在处理，请稍候…</p>}
      {result && (
        <div role="status">
          {'error' in result && <p role="alert">{message(result.error)}</p>}
          {'cancelled' in result && '已取消文件选择。'}
          {'exported' in result && '已导出 ' + result.exported + ' 条记录。'}
          {'added' in result && (
            <p className="panel box">
              合并完成 · 新增 {result.added} · 跳过 {result.skipped} · 冲突 {result.conflicts}
            </p>
          )}
        </div>
      )}
      <Modal
        open={!!preview}
        onOpenChange={() => setPreview(undefined)}
        title="确认合并备份？"
        description="项目数不含全局，记忆和对话数包含全局。"
      >
        {preview && (
          <p>
            {preview.projects} 个项目 · {preview.memories} 条记忆 · {preview.versions} 个旧版本 ·{' '}
            {preview.turns} 条对话
          </p>
        )}
        <p className="hint">
          只添加缺少的记录，不覆盖、不删除本机内容。校验只能发现损坏，请确认文件来源可信。
        </p>
        <div className="actions">
          <Button variant="secondary" onClick={() => setPreview(undefined)}>
            取消
          </Button>
          <Button onClick={() => start('restore')}>确认合并</Button>
        </div>
      </Modal>
    </>
  )
}
