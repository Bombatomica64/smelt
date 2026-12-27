import { Base, run } from "./plain_base.ts";
class Other extends Base {
  override say(text: string): string { return "other " + text; }
  override async later(text: string): Promise<string> { return "other " + text; }
  override *each(text: string): Generator<string> { yield "other " + text; }
}
export async function main() { console.log(await run(new Base())); console.log(await run(new Other())); }
