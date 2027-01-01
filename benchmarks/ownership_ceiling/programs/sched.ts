// A job scheduler: workers take jobs from linked queues, a heap of events drives the clock, results stay in an LRU cache.
class Job {
  next: Job | null = null;
  attempts = 0;
  finishedAt = 0;
  constructor(readonly id: number, readonly kind: number, readonly cost: number, readonly createdAt: number) {}
}

class JobQueue {
  private head: Job | null = null;
  private tail: Job | null = null;
  length = 0;
  push(job: Job): void {
    job.next = null;
    if (this.tail === null) this.head = job;
    else this.tail.next = job;
    this.tail = job;
    this.length++;
  }
  shift(): Job | null {
    const job = this.head;
    if (job === null) return null;
    this.head = job.next;
    if (this.head === null) this.tail = null;
    job.next = null;
    this.length--;
    return job;
  }
  waiting(now: number): number {
    let sum = 0;
    let job = this.head;
    while (job !== null) {
      sum += now - job.createdAt;
      job = job.next;
    }
    return sum;
  }
}

class Worker {
  current: Job | null = null;
  busy = 0;
  done = 0;
  constructor(readonly name: string, readonly speed: number) {}
}

interface Due { at: number; order: number; worker: Worker }

class DueHeap {
  private items: Due[] = [];
  get size(): number { return this.items.length; }
  private before(a: Due, b: Due): boolean { return a.at < b.at || (a.at === b.at && a.order < b.order); }
  push(event: Due): void {
    const { items } = this;
    items.push(event);
    let i = items.length - 1;
    while (i > 0) {
      const up = (i - 1) >> 1;
      if (!this.before(items[i]!, items[up]!)) break;
      const other = items[up]!;
      items[up] = items[i]!;
      items[i] = other;
      i = up;
    }
  }
  pop(): Due | undefined {
    const { items } = this;
    if (items.length === 0) return undefined;
    const first = items[0];
    const last = items.pop();
    if (items.length > 0 && last !== undefined) {
      items[0] = last;
      let i = 0;
      while (true) {
        let least = i;
        const left = 2 * i + 1;
        if (left < items.length && this.before(items[left]!, items[least]!)) least = left;
        if (left + 1 < items.length && this.before(items[left + 1]!, items[least]!)) least = left + 1;
        if (least === i) break;
        const other = items[least]!;
        items[least] = items[i]!;
        items[i] = other;
        i = least;
      }
    }
    return first;
  }
}

class CacheEntry {
  newer: CacheEntry | null = null;
  older: CacheEntry | null = null;
  constructor(readonly key: number, public value: number) {}
}

class LruCache {
  private entries = new Map<number, CacheEntry>();
  private newest: CacheEntry | null = null;
  private oldest: CacheEntry | null = null;
  hits = 0;
  constructor(private readonly limit: number) {}
  get(key: number): number | undefined {
    const entry = this.entries.get(key);
    if (entry === undefined) return undefined;
    this.hits++;
    this.unlink(entry);
    this.link(entry);
    return entry.value;
  }
  set(key: number, value: number): void {
    const entry = new CacheEntry(key, value);
    this.entries.set(key, entry);
    this.link(entry);
    if (this.entries.size > this.limit && this.oldest !== null) {
      const old = this.oldest;
      this.unlink(old);
      this.entries.delete(old.key);
    }
  }
  private link(entry: CacheEntry): void {
    entry.older = this.newest;
    entry.newer = null;
    if (this.newest !== null) this.newest.newer = entry;
    this.newest = entry;
    if (this.oldest === null) this.oldest = entry;
  }
  private unlink(entry: CacheEntry): void {
    if (entry.newer === null) this.newest = entry.older;
    else entry.newer.older = entry.older;
    if (entry.older === null) this.oldest = entry.newer;
    else entry.older.newer = entry.newer;
  }
}

class Scheduler {
  private readonly queues: JobQueue[] = [new JobQueue(), new JobQueue(), new JobQueue()];
  private readonly events = new DueHeap();
  private readonly cache = new LruCache(500);
  private readonly idle: Worker[];
  private order = 0;
  now = 0;
  finished = 0;
  delay = 0;
  waited = 0;
  constructor(readonly workers: Worker[]) { this.idle = [...workers]; }
  submit(job: Job): void {
    const known = this.cache.get(job.kind);
    if (known !== undefined) {
      this.finish(job, known);
      return;
    }
    this.queues[job.cost < 20 ? 0 : job.cost < 60 ? 1 : 2]!.push(job);
  }
  private finish(job: Job, result: number): void {
    job.finishedAt = this.now;
    this.finished++;
    this.delay += this.now - job.createdAt + (result & 1);
  }
  private nextJob(): Job | null {
    for (const queue of this.queues) {
      const job = queue.shift();
      if (job !== null) return job;
    }
    return null;
  }
  private dispatch(): void {
    while (this.idle.length > 0) {
      const job = this.nextJob();
      if (job === null) return;
      const worker = this.idle.pop()!;
      worker.current = job;
      job.attempts++;
      const time = Math.ceil(job.cost / worker.speed);
      worker.busy += time;
      this.events.push({ at: this.now + time, order: this.order++, worker });
    }
  }
  step(): boolean {
    this.dispatch();
    const event = this.events.pop();
    if (event === undefined) return false;
    this.now = event.at;
    const { worker } = event;
    const job = worker.current!;
    worker.current = null;
    this.idle.push(worker);
    if (job.attempts < 3 && random(10) === 0) {
      this.queues[2]!.push(job);
    } else {
      worker.done++;
      this.cache.set(job.kind, job.cost * 7);
      this.finish(job, job.cost);
    }
    return true;
  }
  sample(): void { for (const queue of this.queues) this.waited += queue.waiting(this.now); }
}

let seed = 99;
function random(limit: number): number {
  seed = (seed * 48271) % 2147483647;
  return seed % limit;
}

const workers: Worker[] = [];
for (let i = 0; i < 24; i++) workers.push(new Worker(`worker-${i}`, 1 + (i % 4)));
const scheduler = new Scheduler(workers);
let id = 0;
for (let tick = 0; tick < 40000; tick++) {
  const arriving = random(tick % 2000 < 1000 ? 12 : 7);
  for (let i = 0; i < arriving; i++) scheduler.submit(new Job(id++, random(4000), 1 + random(100), scheduler.now));
  for (let i = 0; i < 5; i++) scheduler.step();
  if (tick % 50 === 0) scheduler.sample();
}
while (scheduler.step()) { /* run until every queue is empty */ }
console.log(id, scheduler.finished, scheduler.now, scheduler.delay, scheduler.waited);
for (const worker of workers.slice(0, 4)) console.log(worker.name, worker.busy, worker.done);
