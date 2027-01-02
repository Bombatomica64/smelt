// A later operand that writes an object in place leaves the value an earlier one read.
function pair(a: unknown, b: unknown): string { return `${a}|${b}`; }
function size(x: { length: number }): number { return x.length; }
function bytes(): string {
  const ta = new Uint8Array([1, 2, 3]);
  const out: string[] = [];
  out.push(pair(ta[0], ta.fill(9).length));
  const tb = new Uint8Array([1, 2, 3]);
  out.push(pair(tb[0], tb.set([7, 8])));
  const buf = new ArrayBuffer(4);
  const tf = new Uint8Array(buf);
  const view = new DataView(buf);
  out.push(pair(tf[0], view.setUint8(0, 5)));
  out.push(String([tf[1], view.setUint8(1, 6), tf[1]]));
  out.push(String(tf[0] + (view.setUint8(0, 1), tf[0])));
  const total = tf[0] + size(tf.fill(4)) + tf[0];
  out.push(String(total));
  return out.join(" ; ");
}
function others(): string {
  const out: string[] = [];
  const params = new URLSearchParams("a=1");
  out.push(pair(params.size, params.append("b", "2")));
  const url = new URL("https://x.test/p?a=1");
  out.push(pair(url.search, url.searchParams.append("b", "2")));
  out.push(pair(url.href, url.searchParams.delete("a")));
  const d = new Date(5);
  out.push(pair(d.getTime(), d.setTime(7)));
  out.push(pair(+d, d.setUTCSeconds(1)));
  const re = /a/g;
  out.push(pair(re.lastIndex, re.test("aa")));
  out.push(pair(re.lastIndex, "aa".replace(re, "b")));
  const m = new Map([["a", 1]]);
  out.push(pair(m.size, m.set("b", 2).size));
  const e = new Error("x");
  out.push(pair(e.message, Object.assign(e, { message: "y" }).message));
  return out.join(" ; ");
}
function typed(d: Date): string { const before = d; d.setTime(9); return before.getTime() + ""; }
console.log(bytes());
console.log(others());
console.log(typed(new Date(1)));
export {};
