import { N, LIST, count, Tree, v, o, f, E, NS } from "./a.ts";

export const bLog: string[] = [];
export function readK(): string {
  try {
    return `${o.k}`;
  } catch (error) {
    return (error as Error).name;
  }
}
bLog.push(`b readK early: ${readK()}`);
function failed(name: string, error: unknown): void {
  const e = error as Error;
  bLog.push(`b ${name}: ${e.name}: ${e.message}`);
}
try {
  bLog.push(`b N=${N}`);
} catch (e) {
  failed("N", e);
}
try {
  bLog.push(`b LIST=${LIST.length}`);
} catch (e) {
  failed("LIST", e);
}
try {
  bLog.push(`b count=${count + 1}`);
} catch (e) {
  failed("count", e);
}
try {
  bLog.push(`b Tree=${Tree.n}`);
} catch (e) {
  failed("Tree", e);
}
try {
  bLog.push(`b v=${v} ${typeof v}`);
} catch (e) {
  failed("v", e);
}
try {
  bLog.push(`b o=${o.k}`);
} catch (e) {
  failed("o", e);
}
try {
  bLog.push(`b f=${f()}`);
} catch (e) {
  failed("f", e);
}
try {
  bLog.push(`b E=${E.A}`);
} catch (e) {
  failed("E", e);
}
try {
  bLog.push(`b NS=${NS.x}`);
} catch (e) {
  failed("NS", e);
}
export function bLate(): string {
  return [N, LIST.length, count, Tree.n, v, o.k, f(), E.A, NS.x].join(",");
}
