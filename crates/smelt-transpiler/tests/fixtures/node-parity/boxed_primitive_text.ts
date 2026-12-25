// A `String` object with properties of its own converts to its text.
type Escaped = string & { isEscaped: true; callbacks?: number[] };
function raw(value: unknown, callbacks?: number[]): Escaped {
  const escaped = new String(value) as Escaped;
  escaped.isEscaped = true;
  if (callbacks) escaped.callbacks = callbacks;
  return escaped;
}
const e = raw("<b>", [1, 2]);
console.log(String(e), `${e}`, e + "!", e.toString(), e.length, e.isEscaped, e.callbacks);
const list: (string | Escaped)[] = ["a", raw("c")];
console.log(list.join("|"), String(list), list.map((x) => typeof x).join());
const u: unknown = raw("deep");
console.log(String(u), `${u}`, typeof u, JSON.stringify(u), JSON.stringify({ u }));
const boxed = Object.assign(new String("boxed"), { tag: 1 });
console.log(String(boxed), boxed.tag, boxed.toUpperCase(), boxed == ("boxed" as unknown), boxed.valueOf() === "boxed");
const n = Object.assign(new Number(4), { unit: "px" });
console.log(String(n), `${n}${n.unit}`, (n as unknown as number) + 1, n.toFixed(1));
