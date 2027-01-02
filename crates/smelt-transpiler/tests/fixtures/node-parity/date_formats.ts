// Dates in the words of a locale: everything the program finds out as it runs.

function text(run: () => string): string {
  try {
    return run();
  } catch (error) {
    return error instanceof Error ? `${error.name}: ${error.message}` : "?";
  }
}

const march = new Date(Date.UTC(2026, 2, 9, 14, 5, 7, 42));
const summer = new Date(Date.UTC(1999, 6, 31, 22, 59, 1));
const locales = [
  "en", "en-GB", "it", "de-AT", "fr-CA", "es-MX", "pt-BR", "sv", "pl", "ru", "el", "tr", "he", "ar-EG", "fa-IR",
  "th-TH", "ja-JP", "zh-TW", "ko", "hi", "ka", "en-u-ca-hebrew", "ja-JP-u-ca-japanese", "zh-u-ca-chinese",
  "ar-SA-u-ca-islamic-umalqura", "de-u-nu-arab-hc-h12", "zz", "und", "iw", "zh-Hant-HK", "en-US-posix",
];
const choices: Intl.DateTimeFormatOptions[] = [
  {},
  { day: "numeric", month: "long", year: "numeric" },
  { weekday: "short", day: "2-digit", month: "short" },
  { dateStyle: "full", timeStyle: "long", timeZone: "Europe/Rome" },
  { dateStyle: "medium" },
  { timeStyle: "short", hour12: true },
  { hour: "numeric", minute: "2-digit", timeZone: "Asia/Kolkata", timeZoneName: "short" },
  { era: "short", year: "numeric", month: "narrow" },
  { second: "numeric", fractionalSecondDigits: 2 },
  { hour: "numeric", dayPeriod: "short", timeZone: "+05:45" },
  { timeZoneName: "longGeneric", timeZone: "America/St_Johns" },
];
for (const locale of locales) {
  for (const options of choices) {
    console.log(locale, text(() => new Intl.DateTimeFormat(locale, options).format(march)), "|", summer.toLocaleString(locale, options));
  }
  const format = new Intl.DateTimeFormat(locale, choices[1]);
  console.log(format.formatRange(summer, march), "|", format.formatRange(march, march));
  console.log(format.formatToParts(march).map((part) => `${part.type}=${part.value}`).join());
  console.log(JSON.stringify(format.resolvedOptions()));
}

const wrong: [string, Intl.DateTimeFormatOptions][] = [
  ["x_y", {}],
  ["", {}],
  ["en", { timeZone: "Mars/Base" }],
  ["en", { dateStyle: "long", day: "numeric" }],
  ["en", { calendar: "!" }],
];
for (const [locale, options] of wrong) {
  console.log(text(() => new Intl.DateTimeFormat(locale, options).format(march)));
  console.log(text(() => march.toLocaleTimeString(locale, options)));
}
console.log(text(() => new Intl.DateTimeFormat("en").format(NaN)), new Date(NaN).toLocaleDateString("it"));

// A list of locales takes the first one there is, and a locale may be left out.
const wanted: string[] = ["zz", "it-CH", "de"];
const named = (locale?: string): string => march.toLocaleDateString(locale, { month: "long" });
console.log(march.toLocaleDateString(wanted, { dateStyle: "full" }), named(), named("sv"));
console.log(new Intl.DateTimeFormat(wanted).resolvedOptions().locale, Intl.DateTimeFormat.supportedLocalesOf(wanted).join());

// A format is an object: kept in a map, erased, compared.
const formats = new Map<string, Intl.DateTimeFormat>();
function kept(locale: string): Intl.DateTimeFormat {
  let format = formats.get(locale);
  if (!format) {
    format = new Intl.DateTimeFormat(locale, { month: "long" });
    formats.set(locale, format);
  }
  return format;
}
console.log(kept("fr").format(march), kept("es").format(0), kept("fr") === kept("fr"), kept("fr") === kept("es"));
const erased: unknown = kept("fr");
console.log(erased instanceof Intl.DateTimeFormat, march instanceof Date, Object.prototype.toString.call(erased), JSON.stringify(erased));
console.log(erased instanceof Intl.DateTimeFormat ? erased.format(summer) : "no");
console.log([march, summer].map(kept("fr").format).join());
