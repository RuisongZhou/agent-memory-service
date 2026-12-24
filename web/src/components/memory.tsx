import { Badge } from './ui'

export const TypeBadge = ({ type }: { type: 'instruction' | 'fact' }) => (
  <Badge tone={type === 'instruction' ? 'amber' : 'blue'} title={type}>
    {type === 'instruction' ? '常驻规则' : '事实'}
  </Badge>
)
