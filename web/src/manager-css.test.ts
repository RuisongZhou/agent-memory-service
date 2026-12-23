import { build } from 'vite'
import { expect, test } from 'vitest'

test('the packaged manager supports WebView 101 colors, positioning and motion limits', async () => {
  const bundle = await build({ logLevel: 'silent', build: { write: false } })
  expect.assert('output' in bundle)
  const css = bundle.output.find(file => file.fileName.endsWith('.css'))
  expect.assert(css?.type === 'asset')
  const styles = String(css.source)
  expect(styles).toMatch(/--color-indigo-600:\s*(#|rgb\()/)
  expect(styles).toMatch(/transform:\s*translate\(-50%,\s*-50%\)/)
  expect(styles).toMatch(/transform:\s*translateY\(-50%\)/)
  const legacy = styles.match(/@supports not\s*\(translate:\s*0\)\s*\{[^}]+/)?.[0]
  expect(legacy).toMatch(/animation:\s*none\s*!important/)
  expect(legacy).toMatch(/transition:\s*none\s*!important/)
})
