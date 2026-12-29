// A dictionary a promise of an untyped function resolves to is the object the
// function holds. Alone in its program: any other such flow would make every
// dictionary shared.

type Handler<F> = { on: F };
type Load = () => Promise<Record<string, number>>;

const store: Record<string, number> = { n: 1 };

async function load(handler: Handler<Load>): Promise<void> {
  const got = await handler.on();
  got.loaded = 1;
}

load({ on: async () => store }).then(() => console.log(JSON.stringify(store)));
