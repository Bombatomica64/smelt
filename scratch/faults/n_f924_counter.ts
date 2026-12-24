const counter = (n: number, name: string): { up: (by: number) => string; read: () => string } => ({
  up: (by: number) => { n += by; name += '!'; return name + n; },
  read: () => name + n,
});

const c = counter(1, 'n'); console.log(c.up(2), c.read(), c.up(3), c.read());
