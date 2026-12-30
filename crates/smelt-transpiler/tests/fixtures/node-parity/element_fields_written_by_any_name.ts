type Item = { name: string; tags: string[]; in: { deep: string } };
const mk = (n: string): Item => ({ name: n, tags: [n, n + "!"], in: { deep: n + "?" } });
const items: Item[] = [mk("a"), mk("bb"), mk("ccc")];
const ibag: any = items;
const cases: Record<string, () => string> = {
  whole: () => { const n = items[1].name; ibag[1] = mk("w"); return n + items[1].name; },
  field: () => { const n = items[1].name; ibag[1].name = "f"; return n + items[1].name; },
  viaItem: () => { const t = items[1]; const n = t.name; ibag[1].name = "v"; return n + t.name + items[1].name; },
  viaItemWhole: () => { const t = items[1]; const n = t.name; ibag[1] = mk("vw"); return n + t.name + items[1].name; },
  inner: () => { const t = items[1]; const d = t.in; const x = d.deep; ibag[1].in.deep = "i"; return x + d.deep + items[1].in.deep; },
  set: () => { const t = items[0]; const n = t.name; Reflect.set(ibag, "0", mk("s")); return n + t.name + items[0].name; },
  loop: () => { let o = ""; for (const t of items) { const n = t.name; ibag[0].name = o + "l"; o += n + t.name; } return o; },
};
for (const k of Object.keys(cases)) { try { console.log(k, cases[k]()); } catch (e) { console.log(k, "THREW", String(e)); } }
