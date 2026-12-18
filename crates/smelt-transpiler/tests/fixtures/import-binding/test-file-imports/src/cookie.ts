import { tryDec, note } from './url.ts'
note('cookie;')
export const parse = (s: string): string => tryDec(s)
