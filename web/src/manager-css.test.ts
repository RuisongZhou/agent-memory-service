import { build } from 'vite'
import { expect, test } from 'vitest'

test('the packaged manager has WebView 101 colors and centered controls', async () => {
  const bundle = await build({ logLevel: 'silent', build: { write: false } })
  expect.assert('output' in bundle)
  const css = bundle.output.find(file => file.fileName.endsWith('.css'))
  expect.assert(css?.type === 'asset')
  const styles = String(css.source)
  expect(styles).toMatch(/--color-indigo-600:\s*(#|rgb\()/)
  expect(styles).toMatch(/transform:\s*translate\(-50%,\s*-50%\)/)
  expect(styles).toMatch(/transform:\s*translateY\(-50%\)/)
})
