// hono's escaped strings: a list of callbacks read off an erased value, in a program
// that also calls a method through one. No method takes the callbacks.
type Options = { buffer?: string[]; phase: number };
type Callback = (options: Options) => Promise<string> | undefined;
type Escaped = string & { isEscaped: true; callbacks?: Callback[]; named?: Record<string, Callback> };

class Store {
  rows: number[][] = [];
  keep(rows: number[][]): number { this.rows = rows; return rows.length; }
}
const service: any = new Store();
const rows: any = [[1], [2]];
console.log(service.keep(rows));
rows.push([3]);
console.log(rows.length, service.keep(rows));

function raw(value: unknown, callbacks?: Callback[]): Escaped {
  const escaped = { value, isEscaped: true } as any;
  escaped.callbacks = callbacks;
  escaped.named = { first: callbacks?.[0] };
  return escaped as Escaped;
}
function run(text: string | Escaped, buffer: string[]): number {
  const callbacks = (text as Escaped).callbacks as Callback[];
  if (!callbacks?.length) return 0;
  callbacks.forEach((callback) => callback({ buffer, phase: 1 }));
  const named = (text as Escaped).named as Record<string, Callback>;
  named.first({ buffer, phase: 2 });
  return callbacks.length;
}
const buffer: string[] = ["<p>"];
const page = raw("<p>", [
  ({ buffer, phase }) => { if (buffer) buffer[0] += "a" + phase; return undefined; },
  ({ buffer }) => { if (buffer) buffer[0] += "b"; return Promise.resolve("x"); },
]);
console.log(run(page, buffer), run("plain", buffer), buffer[0]);
