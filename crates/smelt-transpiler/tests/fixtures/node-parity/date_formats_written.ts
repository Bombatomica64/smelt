// Dates in the words of a locale: everything stands in the program, so the compiler settles it.

const dates = [new Date(Date.UTC(2026, 2, 29, 0, 59, 7)), new Date(Date.UTC(2026, 9, 25, 1, 30, 0)), new Date(0)];
const DAY: Intl.DateTimeFormatOptions = { day: "numeric", month: "long" };
const SHORT = { dateStyle: "short", timeStyle: "short" } as const;
const clock = new Intl.DateTimeFormat("en-US", { hour: "numeric", minute: "2-digit", second: "2-digit", hour12: false });
const long = new Intl.DateTimeFormat("de-DE", { dateStyle: "full", timeStyle: "full", timeZone: "America/New_York" });
const span = new Intl.DateTimeFormat("en-GB", { month: "short", day: "numeric", year: "numeric" });

for (const date of dates) {
  console.log(date.toLocaleDateString("it-IT"), date.toLocaleTimeString("it-IT"), date.toLocaleString("it-IT"));
  console.log(date.toLocaleDateString("it-IT", DAY), date.toLocaleDateString("it-IT", { ...DAY, year: "numeric" }));
  console.log(date.toLocaleString("en-GB", SHORT), date.toLocaleString("fa-IR", SHORT), date.toLocaleString("ja-JP-u-ca-japanese", SHORT));
  console.log(date.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit", timeZone: "UTC", timeZoneName: "short" }));
  console.log(date.toLocaleTimeString("en-US", { timeZoneName: "long" }), date.toLocaleTimeString("en-US", { hour12: false }));
  console.log(clock.format(date), long.format(date), span.formatRange(dates[2], date));
  console.log(span.formatToParts(date).map((part) => `${part.type}:${part.value}`).join("|"));
  console.log(span.formatRangeToParts(dates[2], date).map((part) => `${part.type}:${part.value}:${part.source}`).join("|"));
}
console.log(dates.map(span.format).join("; "), Object.keys(span.resolvedOptions()).join());
const { locale, timeZone, month } = span.resolvedOptions();
console.log(locale, timeZone, month, long.resolvedOptions().timeZone, clock.resolvedOptions().hour12, clock.resolvedOptions().hourCycle);
console.log(Intl.DateTimeFormat().resolvedOptions().timeZone, new Intl.DateTimeFormat(new Intl.Locale("sv-SE"), DAY).format(dates[0]));
console.log(String(span), span);
