type Read = () => string;
const show = (reads: Read[]): string => reads.map((f) => f()).join();
function* three(): Generator<number> { yield 1; yield 2; yield 3; }
function caught(): string {
  const reads: Read[] = [];
  for (const n of [1, 2]) {
    try { throw new Error(`e${n}`); } catch (error) { reads.push(() => (error as Error).message); }
  }
  return show(reads);
}
function sources(): string {
  const reads: Read[] = [];
  for (const c of "ab") reads.push(() => c);
  for (const s of new Set([7, 8])) reads.push(() => `${s}`);
  for (const g of three()) reads.push(() => `${g}`);
  for (const [k] of Object.entries({ x: 1, y: 2 })) reads.push(() => k);
  [5, 6].forEach((n) => { const own = n; reads.push(() => `${own}`); });
  return show(reads);
}
function helpers(): string {
  const reads: Read[] = [];
  for (const n of [1, 2]) {
    function helper(): string { return `h${n}`; }
    const local = { n };
    const { n: renamed, ...rest } = { n, other: n * 2 };
    reads.push(() => helper() + local.n + renamed + rest.other);
  }
  let k = 0;
  while (k < 2) { const now = k; k += 1; reads.push(() => `${now}/${k}`); }
  return show(reads);
}
const nested = (): string => {
  const reads: Read[] = [];
  let v = 0;
  for (const n of [1, 2]) { v = n; reads.push(() => `${v}`); }
  return show(reads);
};
const wait = async (n: number): Promise<number> => n * 3;
function plain(n: number): number { return n * 5; }
async function awaited(): Promise<string> {
  const reads: Read[] = [];
  let v = 0;
  let w = 0;
  for (const n of [1, 2]) { v = await wait(n); w = plain(n); reads.push(() => `${v} ${w}`); }
  for (const n of [1, 2]) { const own = await wait(n); const mine = plain(n); reads.push(() => `${own} ${mine}`); }
  return show(reads);
}
function branches(flag: boolean): string {
  const reads: Read[] = [];
  let v = "a";
  for (const n of [1, 2, 3]) {
    if (n === 2 && flag) v = "b";
    reads.push(() => v);
    switch (n) { case 3: { const own = n; reads.push(() => `s${own}`); break; } default: }
  }
  return show(reads);
}
console.log(caught(), sources(), helpers());
console.log(nested(), await awaited(), branches(true), branches(false));
