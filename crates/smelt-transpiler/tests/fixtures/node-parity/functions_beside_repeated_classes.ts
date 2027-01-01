// A function declared beside a class that is made at each evaluation and reads the same variables.
function f(n: number, text: string): string {
  let count = 0;
  class Local { n = n; text = text; bump(): number { count += 1; return count; } }
  function pick(): typeof Local { count += 10; console.log("picked", n, text); return Local; }
  function shadow(n: string): string { return n + text; }
  function outer(): number { function inner(): number { return n * 2; } return inner() + n; }
  function again(times: number): number { return times > 0 ? again(times - 1) + n : count; }
  function* each() { yield n; yield text; }
  const made = new (pick())();
  made.bump();
  return `${made.n} ${made.text} ${count} ${shadow("s")} ${n} ${outer()} ${again(2)} ${[...each()].join("+")}`;
}
console.log(f(1, "a"));
console.log(f(2, "b"));
async function g(n: number): Promise<number> { class Local { n = n; } async function later(): Promise<number> { await null; return n + new Local().n; } return later(); }
g(4).then((value) => console.log(value));
