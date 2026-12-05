// A generic method whose body erases a value unrelated to its type
// parameter (`as any` on a response it builds) keeps `T` generic, and the
// `T` it hands to `JSON.stringify` is written by the value's own typed
// writer. The receiver's class arguments default to `any` at most call
// sites, as hono's `Context` does.

class Reply {
  constructor(
    public body: string,
    public status: number,
  ) {}
}

/** A type-level brand: no value ever carries `__payload`. */
type Branded<T> = { readonly __payload?: T };
type JsonReply<T> = Reply & Branded<T>;

interface Env {
  label?: string;
}

class Ctx<E extends Env = any, P extends string = any> {
  status = 200;
  env: E | undefined = undefined;
  path: P | undefined = undefined;

  #reply(text: string | undefined, status: number | undefined): Reply {
    return new Reply(text ?? "", status ?? this.status);
  }

  json = <T extends object | string | number | boolean | null>(
    object: T,
    status?: number,
  ): JsonReply<T> => {
    return this.#reply(JSON.stringify(object), status) as any;
  };

  text<T extends string>(value: T): JsonReply<T> {
    const reply = this.#reply(value, undefined) as any;
    reply.status = 202;
    return reply;
  }
}

/** A free generic function with the same shape: the erased value is not `T`. */
function describe<T>(value: T, note: string): string {
  const meta = { note, at: note.length } as any;
  return `${meta.note}/${meta.at}:${JSON.stringify(value)}`;
}

interface Todo {
  id: number;
  title: string;
  done: boolean;
}

interface Page {
  items: Todo[];
  next: number | null;
}

const todos: Todo[] = [
  { id: 1, title: 'quote " and \\ and  ', done: false },
  { id: 2, title: "caffè ☕ 😀 \ud800", done: true },
];

const plain = (c: Ctx): Reply => c.json(todos);
const routed = (c: Ctx<Env, "/:id">): Reply => c.json(todos[0], 201);
const paged = (c: Ctx): Reply => c.json({ items: todos, next: null } as Page);
const scalar = (c: Ctx): Reply => c.json(42);
const missing = (c: Ctx): Reply => c.json(null, 404);

const ctx = new Ctx();
for (const handler of [plain, routed, paged, scalar, missing]) {
  const reply = handler(ctx);
  console.log(reply.status, reply.body);
}
console.log(ctx.text("hello").status, ctx.text("hello").body);
const pair: number[] = [1, 2];
const second: Todo = todos[1];
console.log(describe(second, "todo"), describe(pair, "list"));

// A record that views gave an open shape (a property added, deleted, or
// overwritten with a value of another type) is written as the object is.
function tag(p: any): void {
  p.extra = [1, "two"];
}
function drop(p: any): void {
  delete p.title;
}
function retype(p: any): void {
  p.done = "yes";
}
const live: Todo[] = [
  { id: 10, title: "plain", done: false },
  { id: 11, title: "tagged", done: true },
  { id: 12, title: "dropped", done: false },
  { id: 13, title: "retyped", done: false },
];
tag(live[1]);
drop(live[2]);
retype(live[3]);
live[0].title = "mutated";
console.log(plain(new Ctx()).body.length, ctx.json(live).body);
console.log(JSON.stringify(live[1]), JSON.stringify(live[0]));
