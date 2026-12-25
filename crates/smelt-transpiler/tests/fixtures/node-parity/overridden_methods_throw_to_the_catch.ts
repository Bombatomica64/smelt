// What an overridden method throws reaches the `catch` of its caller.
class Refused extends Error {
  constructor(readonly code: number) { super('refused ' + code); }
}
const SENTINEL = { sentinel: true };

abstract class Rule {
  abstract test(value: number): boolean;
  async later(value: number): Promise<number> {
    return value;
  }
  limit(): number { return 10; }
  run(value: number): string { return this.test(value) ? 'yes' : 'no'; }
}
class Small extends Rule {
  test(value: number): boolean {
    if (value < 0) throw new Refused(value);
    return value < this.limit();
  }
}
class Odd extends Small {
  test(value: number): boolean {
    if (value === 7) throw SENTINEL;
    return value % 2 === 1 && super.test(value);
  }
  limit(): number {
    throw new RangeError('odd has no limit');
  }
  async later(value: number): Promise<number> {
    if (value > 3) throw new Refused(value);
    return value * 2;
  }
}
function say(e: unknown): string {
  if (e === SENTINEL) return 'sentinel';
  if (e instanceof Refused) return 'refused:' + e.code + ':' + e.name;
  if (e instanceof RangeError) return 'range:' + e.message;
  return 'other';
}
function direct(rule: Rule, value: number): string {
  try { return String(rule.test(value)); } catch (e) { return say(e); }
}
function inherited(rule: Rule, value: number): string {
  try { return rule.run(value); } catch (e) { return say(e); }
}
function nested(rule: Rule, value: number): string {
  try {
    try { return inner(rule, value); } finally { console.log('inner left'); }
  } catch (e) { return say(e); }
}
function inner(rule: Rule, value: number): string { return rule.test(value) ? 'in' : 'out'; }
function inCallback(rules: Rule[], value: number): string {
  try { return rules.map((rule) => rule.test(value)).join('|'); } catch (e) { return say(e); }
}
async function awaited(rule: Rule, value: number): Promise<string> {
  try { return String(await rule.later(value)); } catch (e) { return say(e); }
}
async function main(): Promise<void> {
  const rules: Rule[] = [new Small(), new Odd()];
  for (const rule of rules) {
    for (const value of [-1, 2, 3, 7]) {
      console.log(value, direct(rule, value), inherited(rule, value), nested(rule, value), await awaited(rule, value));
    }
  }
  console.log(inCallback(rules, 2), inCallback(rules, 7), inCallback(rules, -2));
}
main();
