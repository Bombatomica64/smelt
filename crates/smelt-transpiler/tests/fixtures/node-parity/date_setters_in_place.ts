// Every `Date` setter writes the date OBJECT in place, whatever place the
// receiver is read from (a local, a field, an array element, a parameter, an
// alias), and answers the new time value: `setTime` on a local was an
// assignment that did not compile, and `obj.at.setTime(t)` was dropped.
class Event {
  constructor(public at: Date) {}
}
class Calendar {
  days: Date[] = [new Date(0), new Date(1000)];
  first(): Date {
    return this.days[0];
  }
}

function bump(x: Date): number {
  return x.setUTCFullYear(x.getUTCFullYear() + 1);
}

function main(): void {
  const d = new Date(Date.UTC(2020, 0, 15, 10, 30, 0));
  console.log(d.setTime(Date.UTC(2021, 5, 1)), d.toISOString());
  const ev = new Event(new Date(0));
  ev.at.setTime(86400000);
  console.log(ev.at.toISOString());
  ev.at.setUTCHours(23, 59, 58, 999);
  console.log(ev.at.toISOString());
  console.log(bump(ev.at), ev.at.toISOString());
  const ds: Date[] = [new Date(0), new Date(1000)];
  ds[1].setUTCFullYear(1999);
  console.log(ds[1].toISOString());
  const cal = new Calendar();
  cal.first().setUTCMonth(3);
  cal.days[1].setUTCMinutes(7);
  console.log(cal.days[0].toISOString(), cal.days[1].toISOString());
  const u = new Date(Date.UTC(2020, 1, 29, 12, 0, 0));
  u.setUTCMonth(5);
  u.setUTCDate(3);
  u.setUTCHours(4);
  u.setUTCMinutes(5);
  u.setUTCSeconds(6);
  u.setUTCMilliseconds(7);
  console.log(u.toISOString());
  const r = u.setUTCDate(10);
  console.log(r, typeof r, u.getUTCDate());
  const alias = d;
  alias.setUTCMonth(11);
  console.log(d.toISOString(), alias === d);
  const bad = new Date(5);
  console.log(bad.setTime(NaN), bad.getTime(), bad.setUTCDate(3));
  const local = new Date(2000, 0, 1);
  local.setFullYear(2001);
  local.setMonth(1);
  local.setDate(2);
  local.setHours(3, 4, 5, 6);
  local.setMinutes(7);
  local.setSeconds(8);
  local.setMilliseconds(9);
  console.log(local.getFullYear(), local.getMonth(), local.getDate(), local.getHours(), local.getMinutes(), local.getSeconds(), local.getMilliseconds());
}

main();
