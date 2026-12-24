declare const Memory: {
  execute(project: string, body: string): string
  backup(operation: string, digest: string): void
}
export type AppSource = {
  kind: 'agent' | 'runtime'
  caller: string
  session?: string
  app?: { name?: string; packageName?: string; selfReported: boolean; imported?: boolean }
}
export type Actor = AppSource | { kind: 'manager' | 'binder'; caller: string; session?: string; app?: never }
export type Stamp = { at: number; actor: Actor }
export type Metadata = { created?: Stamp; modified?: Stamp; restored?: number }
export type Row = {
  trace?: Metadata
  returns?: number
  lastReturn?: number
  memoryId: number
  projectId: string
  category: 'fact' | 'instruction'
  text: string
  topic: string
  revision: number
  sessionId?: string
}
export type Distribution = { project: string; facts: number; rules: number; turns: number }
export type Page<T> = { items: T[]; nextCursor: number | null }
export type Preview = { projects: number; memories: number; turns: number; versions: number; digest: string }
export type Result = { added: number; skipped: number; conflicts: number }
export type Transfer = Preview | Result | { exported: number } | { error: string } | { cancelled: true }

declare global {
  interface Window {
    onBackup?: (result: Transfer) => void
  }
}

const errors: Record<string, string> = {
  BUSY: '上一次备份操作仍在处理中，请稍后重试。',
  INVALID: '请检查项目、主题格式与内容长度。',
  CONFLICT: '版本冲突或目标已有相同内容。请保留草稿，关闭后刷新。',
  BACKUP_CORRUPT: '备份不完整或校验失败，请重新选择文件。',
  BACKUP_FORMAT: '备份字段无效、重复或内容超限。',
  BACKUP_CHANGED: '文件与预览不一致，请重新选择并检查。',
  BACKUP_VERSION: '无法识别备份格式或版本。',
  BACKUP_LIMIT: '超出备份上限（32 MiB、含历史共 10 万条、每条最多 12 个旧版本）。本次操作未完成。',
  DOCUMENT: '无法读写该文档，请检查位置、权限或可用空间。',
  UNKNOWN_RESULT: '未收到恢复结果，请刷新核对。可以再次合并同一文件。',
}
export const message = (code: string) => errors[code] ?? '操作失败，请检查服务和设备可用空间。'
export const scopeName = (project: string) => project || '全局'
export function request<T>(body: object, project = ''): T {
  const data = JSON.parse(Memory.execute(project, JSON.stringify(body)))
  if (data.error) throw new Error(message(data.error))
  return data
}
export type Summary = Page<Distribution> & { totals: Omit<Distribution, 'project'> & { projects: number } }
export function overview(cursor: number) {
  return request<Summary>({ op: 'overview', cursor })
}
export function sources(project: string, cursor: number) {
  return request<Page<AppSource>>({ op: 'sources', project: project === '*' ? null : project, cursor })
}
export function save(original: Row, draft: Row) {
  return request<{ duplicate?: boolean }>(
    {
      op: 'put',
      memoryId: original.memoryId,
      expectedRevision: original.revision,
      category: draft.category,
      text: draft.text,
      topic: draft.topic,
      destination: draft.projectId,
      sessionId: original.projectId === draft.projectId ? original.sessionId : undefined,
    },
    original.projectId,
  )
}
export function transfer(operation: 'export' | 'preview' | 'restore', digest = '') {
  Memory.backup(operation, digest)
}
