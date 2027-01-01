// Static fields and static blocks run in the order they are written in.
function add(of: { count: number }): void { of.count += 10; }
class Tally { static { add(Tally); } static count = 1; static name2 = "n"; static on = true; }
console.log(Tally.count, Tally.name2, Tally.on);
class Made { static first = new Made(); static made = 0; static title: string | undefined = "t"; constructor() { Made.made += 1; Made.title = "early"; } }
console.log(Made.made, Made.title); new Made(); console.log(Made.made, Made.title);
class Kept { static total = 5; static { Kept.total += 1; } static after = 2; static { Kept.after *= 2; Kept.total += Kept.after; } }
console.log(Kept.total, Kept.after);
function raise(of: { level: number }): void { of.level = 3; }
class Base { static { raise(Base); } static level = 1; static bump(): number { return ++this.level; } }
class Sub extends Base { static own = Sub.bump(); static more = 7; }
console.log(Base.level, Sub.level, Sub.own, Sub.more);
function nine(of: { n: number }): void { of.n = 9; }
function local(): number { class In { static { nine(In); } static n = 4; } return In.n; }
console.log(local(), local());
export {};
