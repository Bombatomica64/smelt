const hidden: any = { hits: [] };
export const hit = (n: number) => { hidden.hits.push(n); return hidden.hits.length; };
export const table: Record<string, (n: number) => number> = { hit, twice: (n) => { hit(n); return hit(n); }, count: () => hidden.hits.length };
export default { state: () => hidden };
let current: any = { id: 1 };
export const now = [() => current];
export function next() { current = { id: current.id + 1 }; return current; }
