// What a closure holds: a variable the function is done with, one it reads again, one
// it assigns later, and one that several closures share.
class Box {
  constructor(public label: string, public items: string[]) {}
}

const later: Array<() => string> = [];

// The closure is the last reader of `name`, `box` and `count`.
function keeps(name: string, count: number): () => string {
  const box = new Box(name + "!", [name, name + "2"]);
  const prefix = "p:" + name;
  return () => `${prefix} ${box.label} ${box.items.join("+")} ${count}`;
}

// The function reads `text` after the closure is made, and hands it on.
function readsAgain(text: string): [() => string, string] {
  const both = text + text;
  const f = () => both + "?";
  return [f, both];
}

// Assigned after the closure: the two share the variable.
function sharedLater(): [string, string] {
  let state = "before";
  const read = () => state;
  const first = read();
  state = "after";
  return [first, read()];
}

// Written by the closure and read by a sibling: one variable for three.
function counter(start: number) {
  let n = start;
  const log: string[] = [];
  const up = () => { n += 1; log.push("up" + n); };
  const get = () => n;
  const all = () => log.join(",");
  return { up, get, all };
}

// A fresh variable each turn; the list outlives the loop.
function perTurn(words: string[]): string[] {
  const made: Array<() => string> = [];
  const shared = words.join("");
  for (const word of words) {
    const own = word + shared.length;
    made.push(() => own + shared);
  }
  return made.map((f) => f());
}

// A closure in a closure, called more than once: the outer one keeps what it holds.
function nested(a: string): () => () => string {
  const b = a + "b";
  return () => {
    const c = b + "c";
    return () => a + b + c;
  };
}

// The closure is written where the list calls it, once and twice.
function callbacks(xs: string[], tail: string): string[] {
  const mark = tail + ".";
  const add = (x: string) => x + mark;
  const once = xs.map((x) => mark + x);
  return [...once, ...xs.map(add), ...xs.filter((x) => add(x) !== "a!."), add("z")];
}

function oneCallback(xs: string[], tail: string): string {
  const mark = tail + ";";
  return xs.map((x) => x + mark).join("");
}

function replacer(text: string, by: string): string {
  const put = "<" + by + ">";
  return text.replace(/o/g, (m) => put + m);
}

// The same name in two branches; only one of them makes the closure.
function branches(up: boolean, word: string): string {
  const text = word + "~";
  if (up) {
    const f = () => text.toUpperCase();
    return f() + f();
  }
  return text;
}

// Handlers: the closure is made in a `try` whose `catch` reads the variable.
function guarded(word: string): string {
  const text = word + "#";
  try {
    const f = () => { if (text.length > 2) throw new Error(text); return text; };
    return f();
  } catch (error) {
    return text + (error as Error).message;
  }
}

function* parts(word: string): Generator<string> {
  const text = word + "*";
  const twice = () => text + text;
  yield twice();
  yield twice() + "end";
}

const source = (word: string) => {
  const text = word + "g";
  return function* (): Generator<string> { yield text; yield text + text; };
};

async function waits(word: string): Promise<string> {
  const text = word + "w";
  const f = async () => { await Promise.resolve(); return text + text; };
  return (await f()) + (await f());
}

// The closure changes what it alone holds.
function owner(): () => number {
  const seen: number[] = [];
  let sum = 0;
  return () => { seen.push(seen.length); sum += seen.length; return sum; };
}

// An object two closures hold stays one object.
function together(): [() => void, () => string] {
  const box = new Box("t", []);
  const put = () => { box.items.push("i" + box.items.length); };
  const show = () => box.label + box.items.length;
  return [put, show];
}

function recursive(n: number): number {
  const step = 2;
  const go = (k: number): number => (k <= 0 ? 0 : step + go(k - 1));
  return go(n) + go(1);
}

// The body hands the variable on between the closure and the list that calls it.
function givenAwayBetween(xs: string[], word: string): string {
  const text = word + "=";
  const add = (x: string) => x + text;
  const box = new Box(text, xs);
  return xs.map(add).join() + box.label;
}

// The same with a replacer, which runs once per match.
function replacerGivenAway(word: string): string {
  const mark = word + "/";
  const put = (m: string) => m + mark;
  const kept = [mark];
  return "a1b2".replace(/[0-9]/g, put) + kept.join();
}

// The answer goes to a variable or a field that was there before.
function replacedAgain(text: string, by: string): string {
  const put = "<" + by + ">";
  const seen: string[] = [];
  let at = 0;
  text = text.replace(/o/g, (m) => { seen.push(m + ++at); return put + at; });
  return text + seen.join();
}

// Two counters that only the replacer changes and nothing reads afterwards.
function countedInLoop(words: string[]): string {
  let out = "";
  let turn = 0;
  for (let word of words) {
    let at = 0;
    let sum = 0;
    word = word.replaceAll("o", () => { at += 1; sum += at; return at + "/" + sum; });
    let more = 0;
    let odd = 0;
    word = word.replaceAll(/[a-c]/g, (m) => { more += 1; odd += 2 * more - 1; return m + more + odd; });
    out = out.replace(/;/g, () => { turn += 1; return "|" + turn; });
    out += word + ";";
  }
  return out;
}

function countedOnce(text: string): string {
  let at = 0;
  let sum = 0;
  const first = text.replace(/o/g, () => { at += 1; sum += at; return at + "." + sum; });
  let left = 0;
  return first + text.replaceAll("o", () => { left -= 1; return "" + left; });
}

function replacedInField(word: string): string {
  const mark = word + "/";
  const box = new Box("a1b2", []);
  box.label = box.label.replace(/[0-9]/g, (m) => m + mark);
  return box.label;
}

function mappedAgain(xs: string[], word: string): string {
  const text = word + "=";
  const add = (x: string) => x + text;
  const box = new Box(text, []);
  xs = xs.map(add);
  box.items = xs.map((x) => x + word);
  return xs.join() + box.label + box.items.join();
}

// A captured list that the body changes, and one that only the closure changes.
function lists(xs: number[]): string {
  const seen: number[] = [];
  const doubled = xs.map((x) => { seen.push(x); return x * 2; });
  const total = [...xs];
  const sum = () => total.reduce((a, b) => a + b, 0);
  total.push(100);
  return doubled.join() + "|" + seen.join() + "|" + sum();
}

// Handed on after the closure that changes it was made: both see one list.
function listAndClosure(): [string[], () => number] {
  const names: string[] = [];
  const add = () => names.push("n" + names.length);
  add();
  return [names, add];
}

// The value read before the closure writes the variable.
function snapshot(): string {
  let state = "s0";
  const change = () => { state = state + "+"; };
  const before = state;
  change();
  const between = state;
  change();
  return [before, between, state].join();
}

// The closure is made on one path only, and in a loop that ends with it.
function untilFound(words: string[]): () => string {
  let k = 0;
  while (true) {
    const word = words[k] + "@";
    k += 1;
    if (k === words.length) return () => word + k;
  }
}

function sorted(xs: string[], first: string): string {
  const top = first + "";
  const rank = (x: string) => (x === top ? 0 : 1);
  const by = (a: string, b: string) => rank(a) - rank(b) || a.localeCompare(b);
  return [...xs].sort(by).join() + [...xs].reverse().sort(by).join("") + top;
}

// The list calls the closure where a throw is caught, in a loop.
function searched(xs: string[], refused: string): string {
  const found: string[] = [];
  for (const x of xs) {
    const mark = x + "&";
    try {
      const at = xs.findIndex((y) => {
        if (y === refused) throw new Error(mark + y);
        return y + "&" === mark;
      });
      found.push("at" + at);
    } catch (error) {
      found.push((error as Error).message);
    }
  }
  const last = refused + "$";
  try {
    found.push(...xs.map((x) => { if (x === last) throw new Error(x); return x + last; }));
  } catch {
    found.push("no");
  }
  return found.join();
}

// What the `try` handed on is still there for the closure of its `finally`.
function finallyCloses(word: string, fails: boolean): string {
  const text = word + "^";
  const kept: string[] = [];
  const later: Array<() => string> = [];
  try {
    kept.push(text);
    if (fails) throw new Error(text);
    kept.push(text + "2");
  } catch (error) {
    kept.push((error as Error).message + "c");
  } finally {
    later.push(() => text + kept.length);
  }
  return later.map((f) => f()).join() + kept.join();
}

// The next operation of the chain takes what the callback before it reads.
function chained(xs: string[], word: string): string {
  const take = (one: string) => [one, one + "2"];
  const mark = word + "=";
  const all = xs.map((x) => x + mark).concat(take(mark));
  const last = word + ";";
  const more = xs.map((x) => last + x).concat(last).filter((x) => x !== last);
  return all.join() + more.join();
}

// Maps and sets given up by the body, still held by a closure.
function collections(): string {
  const m = new Map<string, string>([["a", "1"], ["b", "2"]]);
  const s = new Set<string>(["x", "y"]);
  const size = () => m.size + s.size;
  const change = () => { m.set("c", "3"); s.add("z"); };
  const values = [...m.values(), ...s];
  change();
  return values.join() + size();
}

async function main() {
  const kept = keeps("a", 3);
  console.log(kept(), kept());
  const [f, both] = readsAgain("r");
  console.log(f(), both, f());
  console.log(sharedLater().join());
  const c = counter(4);
  c.up(); c.up();
  console.log(c.get(), c.all());
  console.log(perTurn(["x", "yy"]).join());
  const inner = nested("a");
  console.log(inner()(), inner()());
  console.log(callbacks(["a", "b"], "!").join(" "), oneCallback(["a", "b"], "!"));
  console.log(replacer("foo", "x"), branches(true, "w"), branches(false, "w"));
  console.log(guarded("a"), guarded("abc"));
  console.log([...parts("p")].join(), [...source("s")()].join());
  const make = source("t");
  console.log([...make()].join(), [...make()].join());
  console.log(await waits("w"));
  console.log(givenAwayBetween(["a", "b"], "w"), replacerGivenAway("r"));
  console.log(countedInLoop(["foo", "abcoo", "o"]), countedOnce("ooxo"));
  console.log(replacedAgain("foo", "x"), replacedInField("r"), mappedAgain(["a", "b"], "w"));
  console.log(lists([1, 2]), snapshot(), untilFound(["p", "q"])());
  const [names, more] = listAndClosure();
  console.log(names.length, more(), more(), names.join());
  console.log(sorted(["c", "a", "b"], "b"), collections());
  console.log(searched(["a", "b", "c"], "b"), searched(["a", "b"], "z"));
  console.log(finallyCloses("f", false), finallyCloses("f", true), chained(["a", "b"], "c"));
  const own = owner();
  console.log(own(), own(), own());
  const [put, show] = together();
  put(); put();
  console.log(show(), recursive(3));
  for (const word of ["l1", "l2"]) {
    const text = word + "?";
    later.push(() => text);
  }
  console.log(later.map((g) => g()).join());
}
main();
