// A property typed only `undefined` or `null`, on an object an `any` brings in
// with a value there. The object keeps the value: it is not lost, a conversion
// does not throw, and only a read of that property can.
interface Done { value: number; error?: undefined }
interface Cut { size: number; rest: null }
interface Maybe { size: number; rest?: null }
interface Bare { size: number; none: undefined }
type Reply = { ok: true; value: number; error?: undefined } | { ok: false; error: string; value?: undefined };
type Outcome<T> = { ok: true; value: T; error?: undefined } | { ok: false; error: string; value?: undefined };

function show(label: string, read: () => unknown): void {
  try {
    console.log(label, read());
  } catch (error) {
    console.log(label, "threw", error instanceof TypeError);
  }
}

const late: any = { value: 1, error: "late", size: 2, rest: 3, none: [4] };
function value(done: Done): number { return done.value; }
show("unread", () => value(late));
show("keys", () => { const done: Done = late; return Object.keys(done).join(); });
show("json", () => { const done: Done = late; return JSON.stringify(done); });
show("same object", () => { const done: Done = late; done.value = 7; return late.value; });
show("null", () => (late as Cut).size + JSON.stringify({ size: 2, rest: 3 } as any as Cut));
show("null or undefined", () => (late as Maybe).size);
show("undefined", () => (late as Bare).size);
// An asserted object is read where it is; one stored in a declared type becomes that record.
const short: any = { size: 2, rest: 3 };
const listed: any = { size: 2, none: [4] };
show("null, stored", () => { const cut: Cut = short; return cut.size + JSON.stringify(cut) + Object.keys(cut).join(); });
show("null or undefined, stored", () => { const maybe: Maybe = short; return maybe.size + JSON.stringify(maybe); });
show("undefined, stored", () => { const bare: Bare = listed; return bare.size + JSON.stringify(bare); });
show("null, among others", () => { const cut: Cut = late; return cut.size + JSON.stringify(cut) + Object.keys(cut).join(); });
show("null or undefined, among others", () => { const maybe: Maybe = late; return maybe.size + JSON.stringify(maybe); });
show("undefined, among others", () => { const bare: Bare = late; return JSON.stringify({ ...bare }); });
show("typed write", () => {
  const held: any = { extra: 1, size: 2, rest: 3 };
  const cut: Cut = held;
  cut.rest = null;
  cut.size = 4;
  return JSON.stringify(cut) + JSON.stringify(held);
});
show("write through the any", () => {
  const held: any = { extra: 1, size: 2, rest: null };
  const cut: Cut = held;
  held.rest = "in";
  held.more = true;
  return JSON.stringify(cut) + JSON.stringify(held) + Object.keys(cut).join();
});
show("in a list, one object", () => {
  const held: any = { extra: 1, size: 2, rest: 3 };
  const all: any = [held, held];
  const cuts: Cut[] = all;
  cuts[0].size = 5;
  return JSON.stringify(cuts) + held.size + (cuts[0] === cuts[1]);
});

interface Job { id: number; run: (n: number) => number; done?: () => void }
show("with a function", () => {
  const raw: any = { extra: 1, id: 2, run: (n: number): number => n + 1 };
  const all: any = [raw];
  const jobs: Job[] = all;
  jobs[0].id = 6;
  return jobs[0].run(1) + JSON.stringify(jobs) + raw.id + ((jobs[0] as unknown) === raw);
});

function text(reply: Reply): string { return reply.ok ? `v${reply.value}` : `e${reply.error}`; }
const both: any = { ok: false, value: 3, error: "bad" };
show("other arm's value", () => text(both));
show("null where undefined is", () => text({ ok: true, value: 3, error: null } as any));
show("in a list", () => ([both, { ok: true, value: 1 }] as any as Reply[]).map(text).join());
show("in a list, whole", () => JSON.stringify([both] as any as Reply[]));

function outcome<T>(from: Outcome<T>): string { return from.ok ? `v${from.value}` : `e${from.error}`; }
show("generic", () => outcome<string>({ ok: true, value: "x", error: "kept" } as any));
show("generic, whole", () => {
  const from: Outcome<string> = { ok: true, value: "x", error: "kept" } as any;
  return JSON.stringify(from);
});

function cast<T>(from: unknown): T { return from as T; }
show("through a type parameter", () => value(cast<Done>({ value: 5, error: "e" })));
show("through a type parameter, whole", () => JSON.stringify(cast<Done>({ value: 5, error: "e" })));

show("written back", () => {
  const done: Done = { value: 1, error: "gone" } as any;
  done.error = undefined;
  return String(done.error) + JSON.stringify(done);
});
show("written through any", () => {
  const done: Done = { value: 1 };
  const open: any = done;
  open.error = 9;
  return done.value + JSON.stringify(done);
});
show("absent", () => { const done: Done = { value: 1 } as any; return String(done.error) + JSON.stringify(done); });
show("present undefined", () => {
  const done: Done = { value: 1, error: undefined } as any;
  return String(done.error);
});
