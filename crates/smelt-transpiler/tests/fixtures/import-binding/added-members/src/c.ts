import { Tree } from "./b.ts";
import { Point } from "./a.ts";
declare module "./b.ts" { interface Tree<T> { last?: T } }
declare module "./a.ts" { interface Point { weight?: number } }
export function grow(t: Tree<string>, s: string): void { t.items.push(s); t.last = s; }
export function weigh(p: Point): void { p.weight = p.x * 2; }
