// Lists of the objects of a class, of which only fields are read.
/** @columns */
class Hit {
  readonly at: number;
  readonly path: string;
  readonly status: number;
  readonly size: number;
  readonly agent: string;
  constructor(at: number, path: string, status: number, size: number, agent = "none") {
    if (size < 0) throw new Error("a size below zero");
    this.at = at;
    this.path = path;
    this.status = status;
    this.size = size;
    this.agent = agent;
  }
  line(): string {
    return `${this.at} ${this.path} ${this.status}`;
  }
}
class Log {
  private readonly hits: Hit[] = [];
  add(path: string, status: number, size: number): void {
    this.hits.push(new Hit(this.hits.length, path, status, size));
  }
  total(): number {
    let sum = 0;
    for (const hit of this.hits) sum += hit.size;
    return sum;
  }
  failures(): string[] {
    const found: string[] = [];
    for (const hit of this.hits) if (hit.status >= 400) found.push(hit.path);
    return found;
  }
  last(): string {
    return this.hits[this.hits.length - 1].path + this.hits[this.hits.length - 1].agent;
  }
}
const log = new Log();
["/", "/a", "/b", "/c"].forEach((path, i) => log.add(path, i % 2 ? 404 : 200, i * 100));
console.log(log.total(), log.failures(), log.last());
try {
  log.add("/bad", 500, -1);
} catch (error) {
  console.log((error as Error).message, log.total());
}
console.log(new Hit(1, "/alone", 200, 3).line());
