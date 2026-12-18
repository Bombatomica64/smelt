import { parse } from './cookie.ts'
import { seen } from './url.ts'
console.log(parse('a%20b'), seen())
