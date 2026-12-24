import type { Actor, AppSource } from '../api'

const labels = {
  manager: '本机管理界面',
  agent: '智能体',
  runtime: 'Runtime 调用方',
  binder: '本机应用',
}

function nameOrigin(app: NonNullable<AppSource['app']>) {
  return app.selfReported ? '智能体自报' : '应用显示名'
}

export function SourceOptions({ items, value }: { items: AppSource[]; value: string }) {
  return (
    <>
      <option value="">全部来源</option>
      {Object.entries(labels).map(([key, label]) => (
        <option key={key} value={key}>
          {label}
        </option>
      ))}
      <option value="restored">从备份恢复</option>
      <option value="unknown">升级前写入</option>
      {value.startsWith('caller:') && !items.some(({ caller }) => 'caller:' + caller === value) && (
        <option value={value}>{value.slice('caller:'.length)}</option>
      )}
      {items.length > 0 && (
        <optgroup label="按来源标识筛选（优先显示本机记录的名称）">
          {items.map(({ caller, app }) => (
            <option key={caller} value={'caller:' + caller}>
              {app?.imported && '来自备份，未经本机核实 · '}
              {app?.name && app.name + '（' + nameOrigin(app) + '） · '}
              {caller}
              {app?.packageName && ' · ' + app.packageName}
            </option>
          ))}
        </optgroup>
      )}
    </>
  )
}

export function SourceSummary({ actor }: { actor: Actor }) {
  const { kind, caller, app } = actor
  if (kind === 'manager' || kind === 'binder') return labels[kind]
  return (
    <>
      <bdi>{app?.name || caller}</bdi>
      <small>{app?.name ? nameOrigin(app) : labels[kind]}</small>
      {app?.name && <small>{caller}</small>}
      {!app?.name && app?.packageName && <small>{app.packageName}</small>}
    </>
  )
}

export function Identity({ actor }: { actor: Actor }) {
  const { app } = actor
  return (
    <div className="identity">
      {app?.imported && <small>来自备份，未经本机核实</small>}
      {app?.name && (
        <div>
          <bdi className="text-sm font-medium">{app.name}</bdi> · {nameOrigin(app)}
        </div>
      )}
      {app?.packageName && (
        <div>
          {app.imported ? '备份中的包名' : '系统核实的包名'} · <bdi>{app.packageName}</bdi>
        </div>
      )}
      <small>
        {labels[actor.kind]} · {actor.caller}
        {actor.session && <> · 会话 {actor.session}</>}
      </small>
    </div>
  )
}
