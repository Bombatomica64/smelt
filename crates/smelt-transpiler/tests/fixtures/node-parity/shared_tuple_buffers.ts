type Buf = [string];
type Bufs = [string, ...Promise<string>[]];
const esc = (s: string, buffer: Bufs): void => { buffer[0] += s.replace("<", "&lt;"); };
const b: Bufs = [""];
esc("a<b", b); esc("c", b);
console.log(b[0], b.length);
const put = (s: string, buffer: Buf): void => { buffer[0] += s; };
const c: Buf = [""];
put("x", c); put("y", c);
console.log(c[0]);
class Node1 { constructor(public t: string) {} toStringToBuffer(buffer: Buf): void { buffer[0] += "<" + this.t + ">"; } }
const e: Buf = [""];
for (const n of [new Node1("a"), new Node1("b")]) n.toStringToBuffer(e);
console.log(e[0]);
