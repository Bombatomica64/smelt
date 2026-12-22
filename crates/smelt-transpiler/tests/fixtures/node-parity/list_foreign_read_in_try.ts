// Every kind of read of a list that erased code put a string into, directly in
// a `try`. Node keeps the string and goes on; Smelt's typed list cannot hold it,
// so each read throws, and the `try` it stands in catches that.
function put(xs: unknown[], value: unknown): void {
  xs.push(value);
}
interface Box {
  items: number[];
}
function run(name: string, body: () => string): void {
  try {
    console.log(name, body());
  } catch {
    console.log(name, "ESCAPED");
  }
}
function row(): number[] {
  const made: number[] = [1];
  put(made, "s");
  return made;
}
function nested(): number[][] {
  return [row()];
}

run("index", () => { const xs = row(); try { return `read ${xs[0] === 1}`; } catch { return "caught"; } });
run("length", () => { const xs = row(); try { return `read ${xs.length}`; } catch { return "caught"; } });
run("cell", () => { const xs = nested(); try { return `read ${xs[0][0] === 1}`; } catch { return "caught"; } });
run("optional index", () => { const xs: number[] | undefined = Math.random() < 2 ? row() : undefined; try { return `read ${xs?.[0] === 1}`; } catch { return "caught"; } });
run("optional length", () => { const xs: number[] | undefined = Math.random() < 2 ? row() : undefined; try { return `read ${xs?.length}`; } catch { return "caught"; } });
run("destructure", () => { const xs = row(); try { const [a, b] = xs; return `read ${a !== b}`; } catch { return "caught"; } });
run("spread", () => { const xs = row(); try { const all = [0, ...xs]; return `read ${all.length}`; } catch { return "caught"; } });
run("spread call", () => { const xs = row(); try { return `read ${Math.max(...xs) === 1}`; } catch { return "caught"; } });
run("for of", () => { const xs = row(); try { let n = 0; for (const x of xs) n += x === 1 ? 1 : 0; return `read ${n}`; } catch { return "caught"; } });
run("entries", () => { const xs = row(); try { let n = 0; for (const [i] of xs.entries()) n += i; return `read ${n}`; } catch { return "caught"; } });
run("map", () => { const xs = row(); try { return `read ${xs.map(String).length}`; } catch { return "caught"; } });
run("set", () => { const xs = row(); try { return `read ${new Set(xs).size}`; } catch { return "caught"; } });
run("sort", () => { const xs = row(); try { xs.sort((a, b) => a - b); return "read"; } catch { return "caught"; } });
run("push", () => { const xs = row(); try { xs.push(3); return "read"; } catch { return "caught"; } });
run("pop", () => { const xs = row(); try { return `read ${xs.pop() !== 1}`; } catch { return "caught"; } });
run("condition", () => { const xs: boolean[] = [true]; put(xs, "s"); try { if (xs[0]) return "read"; return "no"; } catch { return "caught"; } });
run("template", () => { const xs = row(); try { return `read ${xs}`; } catch { return "caught"; } });
run("nested join", () => { const xs = nested(); try { return `read ${xs.join()}`; } catch { return "caught"; } });
run("nested string", () => { const xs = nested(); try { return `read ${String(xs)}`; } catch { return "caught"; } });
run("nested flat", () => { const xs = nested(); try { return `read ${xs.flat().length}`; } catch { return "caught"; } });
run("json", () => { const box: Box = { items: row() }; try { return `read ${JSON.stringify(box)}`; } catch { return "caught"; } });
run("clone", () => { const box: Box = { items: row() }; try { return `read ${structuredClone(box).items.length}`; } catch { return "caught"; } });
run("field", () => { const box: Box = { items: row() }; try { return `read ${box.items.length}`; } catch { return "caught"; } });
run("undefined at null", () => { const xs: (number | null)[] = [1, null]; put(xs, undefined); try { return `read ${xs.length}`; } catch { return "caught"; } });
// Neither comparing a list, asking its kind nor storing it reads an element.
run("identity", () => { const xs = row(); try { return `kept ${xs === xs} ${typeof xs} ${Array.isArray(xs)} ${!xs}`; } catch { return "CAUGHT"; } });
run("stored", () => { const xs = row(); try { const held = { xs }; const all = [xs]; return `kept ${Object.keys(held).length + all.length}`; } catch { return "CAUGHT"; } });
