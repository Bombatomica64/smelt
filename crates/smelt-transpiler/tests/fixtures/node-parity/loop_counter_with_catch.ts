// The index of a loop whose `catch` rejoins it, read after each way out of the `try`.
function risky(n: number): number { if (n % 3 === 0) throw new Error("three"); return n; }
function rejoins(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) { try { out += risky(xs[i]); } catch { out += "!" + i; } }
  return out;
}
function continues(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) { try { out += risky(xs[i]); } catch { continue; } finally { out += "/" + i; } }
  return out;
}
function stepsInTry(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    let j = i;
    try { j = j - 1; risky(xs[i]); j = j + 1; } catch { out += "!"; }
    out += j + "=" + (j >= 0 ? xs[j] : "none") + ";";
  }
  return out;
}
function movesInCatch(xs: number[]): string {
  let i = 0; let sum = 0;
  while (i < xs.length) { try { sum += risky(xs[i]); i += 2; } catch { i++; } }
  return i + ":" + sum;
}
function computesAfter(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    let j = i;
    try { j = j - 1; risky(xs[i]); j = j + 2; } catch { out += "!"; }
    const before = j - 1;
    out += before + "=" + (before >= 0 ? xs[before] : "none") + ";";
  }
  return out;
}
// The throw comes from an operation in the middle of the `try`.
function parses(xs: number[], texts: string[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    let j = i;
    try { j = j - 5; const read: number = JSON.parse(texts[i]); j = j + 6; out += read; } catch { out += "!"; }
    const before = j - 1;
    out += before + "=" + (before >= 0 ? xs[before] : "none") + ";";
  }
  return out;
}
function formats(xs: number[], digits: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    let j = i;
    try { j = j - 5; const read = (1.5).toFixed(digits[i]); j = j + 6; out += read; } catch { out += "!"; }
    const before = j - 1;
    out += before + "=" + (before >= 0 ? xs[before] : "none") + ";";
  }
  return out;
}
function readsMember(xs: number[], named: ({ name: string } | undefined)[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    let j = i;
    try { j = j - 5; const read = named[i]!.name; j = j + 6; out += read; } catch { out += "!"; }
    const before = j - 1;
    out += before + "=" + (before >= 0 ? xs[before] : "none") + ";";
  }
  return out;
}
const values = [3, 1, 6, 4, 9];
console.log(rejoins(values), continues(values), stepsInTry(values), movesInCatch(values), rejoins([]));
console.log(computesAfter(values));
console.log(parses([3, 1, 6], ["1", "{", "200"]), formats([3, 1, 6], [1, -1, 2]));
console.log(readsMember([3, 1, 6], [{ name: "q" }, undefined, { name: "z" }]));
