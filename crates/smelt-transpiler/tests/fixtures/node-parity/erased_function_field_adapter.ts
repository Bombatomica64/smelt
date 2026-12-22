class Config {
  static version = 3;
  static make(): Config {
    return new Config();
  }
  static each(f: () => number): number {
    return f() + Config.version;
  }
  id = 1;
}
interface Maker {
  make(): Config;
  each(f: () => number): number;
  version: number;
}
const h: Maker = Config;
const c = h.make();
console.log(c.id, c instanceof Config, Config.make().id, h.each(() => 2));
