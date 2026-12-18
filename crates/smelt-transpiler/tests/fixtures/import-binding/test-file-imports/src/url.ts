// `tryDec` is handed to a call before `dec_` is declared, so its read of
// `dec_` is checked. The check must find `dec_` initialized once this module
// has run, in a test file's run too.
let log = ''
export function note(s: string): void { log += s }
export function seen(): string { return log }
export const tryDec = (str: string): string =>
  str.indexOf('%') !== -1 ? dec_(str) : str
const none: string[] = []
none.forEach((s) => note(tryDec(s)))
note('url;')
export const dec_ = decodeURIComponent
