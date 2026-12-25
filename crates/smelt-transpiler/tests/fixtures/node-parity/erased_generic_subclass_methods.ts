// A generic subclass whose abstract method is called on a list of its base class.
interface Flags { stamped?: boolean; era?: number }
type Options = Required<{ week?: number; names?: { label(n: number): string } }>;

abstract class Setter {
  public abstract priority: number;
  public subPriority = 0;
  public validate<D extends Date>(_date: D, _options?: Options): boolean { return true; }
  public abstract set<D extends Date>(date: D, flags: Flags, options: Options): D | [D, Flags];
}

class ValueSetter<Value> extends Setter {
  public priority: number;
  constructor(
    private value: Value,
    private validateValue: <D extends Date>(date: D, value: Value, options: Options) => boolean,
    private setValue: <D extends Date>(date: D, flags: Flags, value: Value, options: Options) => D | [D, Flags],
    priority: number,
    subPriority?: number,
  ) {
    super();
    this.priority = priority;
    if (subPriority) this.subPriority = subPriority;
  }
  override validate<D extends Date>(date: D, options: Options): boolean { return this.validateValue(date, this.value, options); }
  set<D extends Date>(date: D, flags: Flags, options: Options): D | [D, Flags] { return this.setValue(date, flags, this.value, options); }
}

class ZoneSetter extends Setter {
  priority = 10;
  override subPriority = -1;
  set<D extends Date>(date: D, flags: Flags): D { if (flags.stamped) return date; date.setTime(date.getTime() + 1); return date; }
}

abstract class Parser<Value> {
  public abstract priority: number;
  public subPriority?: number;
  public run(text: string, options: Options): { setter: ValueSetter<Value>; rest: string } | null {
    const result = this.parse(text, options);
    if (!result) return null;
    return { setter: new ValueSetter<Value>(result.value, this.validate, this.set, this.priority, this.subPriority), rest: result.rest };
  }
  protected abstract parse(text: string, options: Options): { value: Value; rest: string } | null;
  protected validate<D extends Date>(_date: D, _value: Value, _options: Options): boolean { return true; }
  protected abstract set<D extends Date>(date: D, flags: Flags, value: Value, options: Options): D | [D, Flags];
}

class YearParser extends Parser<{ year: number; short: boolean }> {
  priority = 130;
  parse(text: string) { return text.length < 4 ? null : { value: { year: Number(text.slice(0, 4)), short: false }, rest: text.slice(4) }; }
  override validate<D extends Date>(_date: D, value: { year: number; short: boolean }): boolean { return value.short || value.year > 0; }
  set<D extends Date>(date: D, flags: Flags, value: { year: number; short: boolean }, options: Options): D { flags.era = 1; date.setUTCFullYear(value.year + options.week, 0, 1); return date; }
}
class DayParser extends Parser<number> {
  priority = 90;
  override subPriority = 1;
  parse(text: string) { return { value: Number(text.slice(0, 2)), rest: text.slice(2) }; }
  set<D extends Date>(date: D, flags: Flags, value: number): [D, Flags] { date.setUTCDate(value); return [date, { stamped: true, era: flags.era }]; }
}
class NameParser extends Parser<string> {
  priority = 50;
  parse(text: string) { return { value: text, rest: "" }; }
  set<D extends Date>(date: D, _flags: Flags, value: string, options: Options): D { console.log(value, options.names.label(value.length)); return date; }
}

const parsers: Record<string, Parser<any>> = { y: new YearParser(), d: new DayParser(), n: new NameParser() };

function parse(text: string, format: string): string {
  const options: Options = { week: 0, names: { label: (n) => "#" + n } };
  const setters: Setter[] = [new ZoneSetter()];
  for (const letter of format) {
    const result = parsers[letter].run(text, options);
    if (!result) return "invalid";
    setters.push(result.setter);
    text = result.rest;
  }
  const ordered = setters
    .map((setter) => setter.priority)
    .sort((a, b) => b - a)
    .filter((priority, index, array) => array.indexOf(priority) === index)
    .map((priority) => setters.filter((setter) => setter.priority === priority).sort((a, b) => b.subPriority - a.subPriority))
    .map((group) => group[0]);
  let date = new Date(0);
  const flags: Flags = {};
  for (const setter of ordered) {
    if (!setter.validate(date, options)) return "invalid";
    const result = setter.set(date, flags, options);
    if (Array.isArray(result)) { date = result[0]; Object.assign(flags, result[1]); } else { date = result; }
  }
  return date.toISOString() + JSON.stringify(flags);
}
console.log(parse("199821tail", "ydn"), parse("20", "d"), parse("1998", "y"), parse("20", "y"));
