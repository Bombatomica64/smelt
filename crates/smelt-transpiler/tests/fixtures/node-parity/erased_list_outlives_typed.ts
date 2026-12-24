// The typed list an erased one was made of is gone when the erased one is read as a
// typed list again: it is one array still.
function make(): unknown[] { const xs: number[] = [1]; return xs; }
function plain(): void { const e = make(); const n = e as number[]; n.push(2); console.log("plain", e.length); }
interface Box { items: unknown[] }
function boxed(): Box { const xs: number[] = [1]; return { items: xs }; }
function field(): void { const b = boxed(); const n = b.items as number[]; n.push(2); console.log("field", b.items.length); }
const kept: unknown[] = make();
function constant(): void { const n = kept as number[]; n.push(2); console.log("constant", kept.length); }
function mapped(): Map<string, unknown[]> { const xs: number[] = [1]; return new Map<string, unknown[]>([["a", xs]]); }
function inMap(): void { const m = mapped(); const n = m.get("a") as number[]; n.push(2); console.log("map", m.get("a")!.length); }
function twice(): void {
  const e = make();
  console.log("same", (e as number[]) === (e as number[]));
  const a = e as number[]; const b = e as number[];
  a.push(2); b.push(3);
  console.log("twice", a.length, b.length, e.length, a === b);
}
function drop(e: unknown[]): void { const n = e as number[]; n.push(5); }
function dropped(): void { const e = make(); drop(e); drop(e); console.log("dropped", e.length, (e as number[]).join()); }
function nestedMake(): unknown[] { const xs: number[][] = [[1]]; return xs; }
function nested(): void {
  const e = nestedMake(); const n = e as number[][];
  n[0].push(2); n.push([3]);
  console.log("nested", e.length, (e[0] as unknown[]).length, JSON.stringify(e));
}
function gone(): void {
  const e = make(); { const n = e as number[]; n.push(2); }
  e.push(3); const n = e as number[]; n[0] = 9;
  console.log("gone", JSON.stringify(e), n.length);
}
function text(): unknown { const xs: string[] = ["a"]; return xs; }
function whole(): void { const u = text(); const n = u as string[]; n.push("b"); console.log("unknown", (u as string[]).length, JSON.stringify(u)); }
plain(); field(); constant(); inMap(); twice(); dropped(); nested(); gone(); whole();
