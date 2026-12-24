import { renderToStaticMarkup } from 'react-dom/server'
import { expect, test } from 'vitest'
import { TypeBadge } from './memory'

test('labels the two record types returned by Binder', () => {
  expect(renderToStaticMarkup(<TypeBadge type="instruction" />)).toContain('常驻规则')
  expect(renderToStaticMarkup(<TypeBadge type="fact" />)).toContain('事实')
})
