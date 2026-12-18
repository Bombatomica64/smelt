import { describe, it, expect } from 'vitest'
import { parse } from './cookie.ts'
import { seen } from './url.ts'
describe('parse', () => {
  it('decodes', () => {
    expect(parse('a%20b')).toBe('a b')
  })
  it('ran each module body once, imports first', () => {
    expect(seen()).toBe('url;cookie;')
  })
})
