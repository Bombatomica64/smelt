import * as a from "./a.ts";

export const cLog: string[] = [];
function attempt(name: string, read: () => number): void {
  try {
    cLog.push(`c ${name}=${read()}`);
  } catch (error) {
    const e = error as Error;
    cLog.push(`c ${name}: ${e.name}: ${e.message}`);
  }
}
attempt("N", () => a.N);
attempt("LIST", () => a.LIST.length);
attempt("Tree", () => a.Tree.n);
attempt("o", () => a.o.k);
attempt("f", () => a.f());
attempt("E", () => a.E.A);
attempt("NS", () => a.NS.x);
export function cLate(): string {
  return [a.N, a.LIST.length, a.count, a.Tree.n, a.v, a.o.k, a.f(), a.E.A, a.NS.x].join(",");
}
