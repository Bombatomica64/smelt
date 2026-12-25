const f: string = "%s %j";
function show(fmt: string, n: bigint): void {
  console.log("%d %i", n, n);
  try { console.log(fmt, "a", n); } catch (e) { console.log((e as Error).message); }
}
show(f, 12n);
