import { Base, run } from "./counted_base.ts";
class Other extends Base {
  override say(...all: any[]): string { return "n" + all.length; }
  override async later(...all: any[]): Promise<string> { return "n" + all.length; }
}
console.log(run(new Base()), run(new Other()));
async function go(b: Base) { console.log(await b.later("a"), await b.later("a", 1)); }
export async function main() { await go(new Base()); await go(new Other()); }
