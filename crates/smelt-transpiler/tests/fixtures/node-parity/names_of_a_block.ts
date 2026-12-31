import "./arrows.ts";
import "./captured.ts";
import "./wrong_value.ts";
import "./facts.ts";
import "./read_ahead.ts";
import "./read_ahead_of_two.ts";
const Kind = 5;
interface Later2 { s: string }
{
  type Kind = "a";
  const k: Kind = "a";
  console.log(k);
  const f = (x: Later): string => x.t;
  interface Later { t: string }
  console.log(f({ t: "t" }));
}
interface Later { n: number }
const l: Later = { n: 2 };
const l2: Later2 = { s: "s" };
console.log(Kind + 1, l.n, l2.s);
class S {
  static log: string[] = [];
  static {
    const say = (x: string): void => { S.log.push(x + tail()); };
    function tail(): string { return "!" + end; }
    const end = "?";
    say("hi");
  }
}
console.log(S.log.join());
function gen(): number[] {
  const out: number[] = [];
  function* g(): Generator<number> { const read = (): number => z * 2; yield 1; const z = 3; yield read(); }
  for (const v of g()) out.push(v);
  return out;
}
const h = function (n: number): number { return even(n) ? 1 : 0; function even(k: number): boolean { return k === 0 || odd(k - 1); } function odd(k: number): boolean { return k !== 0 && even(k - 1); } };
console.log(gen(), h(4), h(5));
