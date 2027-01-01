// Hand-written port of sched: queues own their jobs, workers and cache entries are named by position.
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::cmp::Reverse;

struct Job { kind: u32, cost: u32, created_at: u64, attempts: u32, finished_at: u64 }
struct Worker { name: String, speed: u32, current: Option<Job>, busy: u64, done: u32 }

const NONE: usize = usize::MAX;
struct Entry { key: u32, value: u32, newer: usize, older: usize }
struct Lru { entries: HashMap<u32, usize>, slots: Vec<Entry>, free: Vec<usize>, newest: usize, oldest: usize, limit: usize }
impl Lru {
    fn new(limit: usize) -> Self { Self { entries: HashMap::new(), slots: Vec::new(), free: Vec::new(), newest: NONE, oldest: NONE, limit } }
    fn get(&mut self, key: u32) -> Option<u32> { let i = *self.entries.get(&key)?; self.unlink(i); self.link(i); Some(self.slots[i].value) }
    fn set(&mut self, key: u32, value: u32) {
        let entry = Entry { key, value, newer: NONE, older: NONE };
        // As in the source, a key that is there already gets a second entry in the list.
        let i = self.free.pop().unwrap_or(self.slots.len());
        if i == self.slots.len() { self.slots.push(entry) } else { self.slots[i] = entry }
        self.entries.insert(key, i);
        self.link(i);
        if self.entries.len() > self.limit {
            let old = self.oldest;
            self.unlink(old);
            self.entries.remove(&self.slots[old].key);
            self.free.push(old);
        }
    }
    fn link(&mut self, i: usize) {
        self.slots[i].older = self.newest;
        self.slots[i].newer = NONE;
        if self.newest != NONE { let n = self.newest; self.slots[n].newer = i; }
        self.newest = i;
        if self.oldest == NONE { self.oldest = i; }
    }
    fn unlink(&mut self, i: usize) {
        let (newer, older) = (self.slots[i].newer, self.slots[i].older);
        if newer == NONE { self.newest = older } else { self.slots[newer].older = older }
        if older == NONE { self.oldest = newer } else { self.slots[older].newer = newer }
    }
}
struct Random(u64);
impl Random { fn next(&mut self, limit: u64) -> u64 { self.0 = self.0 * 48271 % 2147483647; self.0 % limit } }

struct Scheduler { workers: Vec<Worker>, queues: [VecDeque<Job>; 3], events: BinaryHeap<Reverse<(u64, u32, usize)>>, cache: Lru, idle: Vec<usize>, order: u32, now: u64, finished: u32, delay: u64, waited: u64 }
impl Scheduler {
    fn submit(&mut self, job: Job) {
        if let Some(known) = self.cache.get(job.kind) { return self.finish(job, known); }
        self.queues[if job.cost < 20 { 0 } else if job.cost < 60 { 1 } else { 2 }].push_back(job);
    }
    fn finish(&mut self, mut job: Job, result: u32) {
        job.finished_at = self.now;
        self.finished += 1;
        self.delay += self.now - job.created_at + u64::from(result & 1);
    }
    fn dispatch(&mut self) {
        while !self.idle.is_empty() {
            let Some(mut job) = self.queues.iter_mut().find_map(VecDeque::pop_front) else { return };
            let i = self.idle.pop().unwrap();
            let worker = &mut self.workers[i];
            job.attempts += 1;
            let time = u64::from(job.cost.div_ceil(worker.speed));
            worker.busy += time;
            worker.current = Some(job);
            self.events.push(Reverse((self.now + time, self.order, i)));
            self.order += 1;
        }
    }
    fn step(&mut self, random: &mut Random) -> bool {
        self.dispatch();
        let Some(Reverse((at, _, i))) = self.events.pop() else { return false };
        self.now = at;
        let worker = &mut self.workers[i];
        let job = worker.current.take().unwrap();
        self.idle.push(i);
        if job.attempts < 3 && random.next(10) == 0 { self.queues[2].push_back(job); }
        else { worker.done += 1; self.cache.set(job.kind, job.cost * 7); let cost = job.cost; self.finish(job, cost); }
        true
    }
    fn sample(&mut self) { for queue in &self.queues { self.waited += queue.iter().map(|job| self.now - job.created_at).sum::<u64>(); } }
}
fn main() {
    let mut random = Random(99);
    let workers: Vec<Worker> = (0..24).map(|i| Worker { name: format!("worker-{i}"), speed: 1 + i % 4, current: None, busy: 0, done: 0 }).collect();
    let mut s = Scheduler { idle: (0..24).collect(), workers, queues: Default::default(), events: BinaryHeap::new(), cache: Lru::new(500), order: 0, now: 0, finished: 0, delay: 0, waited: 0 };
    let mut id = 0;
    for tick in 0..40000 {
        for _ in 0..random.next(if tick % 2000 < 1000 { 12 } else { 7 }) {
            id += 1;
            let kind = random.next(4000) as u32;
            s.submit(Job { kind, cost: 1 + random.next(100) as u32, created_at: s.now, attempts: 0, finished_at: 0 });
        }
        for _ in 0..5 { s.step(&mut random); }
        if tick % 50 == 0 { s.sample(); }
    }
    while s.step(&mut random) {}
    println!("{id} {} {} {} {}", s.finished, s.now, s.delay, s.waited);
    for w in &s.workers[..4] { println!("{} {} {}", w.name, w.busy, w.done); }
}
