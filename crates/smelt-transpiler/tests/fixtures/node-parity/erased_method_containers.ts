interface Row { n: number }
interface Config { name: string; tags: string[]; rows?: Row[]; limits: Record<string, number> }
class Service {
  rows: Row[] = [];
  names: string[] = [];
  total(rows: Row[]): number { let sum = 0; for (const row of rows) sum += row.n; return sum; }
  configure(config: Config): string { config.tags.push("seen"); config.limits["max"] = 9; this.names = config.tags; return config.tags.join(); }
  keep(rows: Row[]): number { this.rows = rows; this.rows.push({ n: 100 }); return this.rows.length; }
  all(...rows: Row[]): number { for (const row of rows) row.n += 1; return rows.length; }
  lists(...lists: number[][]): number { for (const list of lists) list.push(0); return lists.length; }
  maybe(rows?: Row[] | null): string { if (rows === null) return "null"; if (rows === undefined) return "none"; rows.push({ n: 1 }); return "" + rows.length; }
  each(rows: Row[], use: (row: Row, at: number) => number): number { return rows.map(use).reduce((a, b) => a + b, 0); }
  either(value: string | Row[]): number { return typeof value === "string" ? value.length : value.push({ n: 0 }); }
  static merge(into: Record<string, Row>, from: Record<string, Row>): number { for (const key in from) into[key] = from[key]; return Object.keys(into).length; }
  async later(rows: Row[]): Promise<number> { await null; rows.push({ n: 3 }); return rows.length; }
}
function t(name: string, f: () => unknown): void {
  try { console.log(name, f()); } catch (e) { console.log(name, "threw", (e as Error).message); }
}
const s: any = new Service();
const typed: Row[] = [{ n: 1 }, { n: 2 }];
t("typed total", () => s.total(typed));
t("typed keep", () => s.keep(typed) + " " + typed.length);
t("typed all", () => s.all(typed[0], typed[1]) + " " + typed[0].n);
const born: any = JSON.parse('[{"n":1},{"n":2}]');
t("born total", () => s.total(born));
t("born each", () => s.each(born, (row: Row, at: number) => row.n * 10 + at));
t("born all", () => s.all(born[0], born[1]) + " " + born[0].n + " " + born[1].n);
const tags: string[] = ["a"];
const limits: Record<string, number> = { min: 1 };
const config: Config = { name: "c", tags, limits };
t("typed config", () => s.configure(config) + " " + tags.join() + " " + limits["max"] + " " + (config.tags === tags));
t("literal config", () => s.configure({ name: "l", tags: ["x"], limits: { min: 1 } }));
t("mixed config", () => s.configure({ name: "m", tags, limits }) + " " + tags.join());
const parsed: any = JSON.parse('{"name":"p","tags":["y"],"limits":{}}');
t("parsed config", () => s.configure(parsed) + " " + parsed.tags.join() + " " + parsed.limits.max);
const list: number[] = [5];
t("typed lists", () => s.lists(list, list) + " " + list.join());
t("maybe", () => s.maybe() + " " + s.maybe(null) + " " + s.maybe(undefined) + " " + s.maybe(typed));
t("either", () => s.either("four") + " " + s.either(typed) + " " + typed.length);
const S: any = Service;
const into: Record<string, Row> = {};
t("static", () => S.merge(into, { a: { n: 1 } }) + " " + Object.keys(into).join());
s.later(typed).then((count: number) => console.log("later", count, typed.length));
