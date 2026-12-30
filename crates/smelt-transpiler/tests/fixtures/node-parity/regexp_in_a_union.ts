type Step = [string, string, RegExp | true];
const steps: Step[] = [["a", "id", /^\d+$/], ["b", "any", true], ["c", "word", /(\w)-(\w)/]];
const texts = ["12", "x-y", "7"];
function walk(all: Step[], t: string): string[] {
  const out: string[] = [];
  for (const step of all) {
    const matcher = step[2];
    if (matcher === true || matcher.test(t)) { out.push(step[1]); }
    if (matcher !== true) {
      const m = matcher.exec(t);
      if (m) { out.push(m[0]); }
    }
  }
  return out;
}
for (const t of texts) { console.log(walk(steps, t).join()); }
// the place where a search goes on is kept by the pattern itself
const sticky: RegExp | true = /a/g as RegExp | true;
const seen: number[] = [];
if (sticky !== true) { while (sticky.test("banana")) { seen.push(sticky.lastIndex); } }
console.log(seen.join());
class Rule { pattern: RegExp | string; constructor(p: RegExp | string) { this.pattern = p; } }
const rules = [new Rule(/b+/), new Rule("n")];
for (const r of rules) { const m = "abbna".match(r.pattern); console.log(m === null ? "none" : m[0] + m.index); }
class Shift { rule: Rule; constructor(r: Rule) { this.rule = r; } toString(): string { this.rule.pattern = "z"; return "xbbx"; } }
const rule = new Rule(/b+/);
const shift = new Shift(rule);
const p = rule.pattern;
if (typeof p !== "string") { console.log(p.test(`${shift}`), typeof rule.pattern); }
