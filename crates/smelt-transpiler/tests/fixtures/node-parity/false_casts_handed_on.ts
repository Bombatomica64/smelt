export {};
type Kind<V> = V extends string ? string : number;
// The cast is false for a number, and nothing needs the number it claims.
function pick<V extends string | number>(value: V, text: string): Kind<V> {
  const twice = text + text;
  return twice as unknown as Kind<V>;
}
const wrong = pick(3, "x");
const held: unknown[] = [wrong];
const other = pick(4, "7");
console.log(wrong, `${wrong}`, held, (wrong as unknown) === "xx", typeof wrong);
console.log(other, JSON.stringify({ other }));
// Here it is true.
const word = pick("am", "x");
console.log(word, word.length);

function kind<V>(value: V): Kind<V> { return value as unknown as Kind<V>; }
const flag = kind(true);
console.log(flag, String(flag), [kind(false), kind("s"), kind(3)]);
console.log(kind(null) === (null as unknown));
