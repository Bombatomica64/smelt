#!/usr/bin/env python3
"""Write the locale tables of `crates/smelt-runtime` from ICU's data files.

    scripts/locale_tables.py            fetch the pinned archive and write the tables
    scripts/locale_tables.py --check    fail when a checked-in table differs
    scripts/locale_tables.py --downloads DIR    keep the fetched files in DIR

The files are those Node 24 is built from, so that a program formats a date as Node
does: ICU's data, and the time zone files that ICU publishes for each release of the
tz database. Their versions and hashes are pinned below; to follow a newer Node,
change them and run the script.

A table has three parts. `strings` holds every text once and `keys` every key,
both in order. `locales` holds one line for each locale: its tag, the tag it
inherits from, and the entries it has of its own, in the order of their keys. An
entry is `key:text`, the numbers of the two in base 36, or the text alone when its
key follows the one before. `@key` for a text sends the reader to another key, from
the locale it started at. A reader looks for a key in the locale, then in the one
it inherits from, and so on to `root`.
"""

import argparse
import calendar
import hashlib
import io
import re
import sys
import time
import urllib.request
import zipfile
from pathlib import Path

VERSION = "78.3"
TZ_VERSION = "2026e"
GITHUB = "https://github.com/unicode-org"
TZ_FILES = f"{GITHUB}/icu-data/raw/6eac2f4d349d9f4a0825103bb41845d8e5ab7add/tzdata/icunew/{TZ_VERSION}/44"
# Where each file comes from, and its SHA-256.
FILES = {
    "icu.zip": (f"{GITHUB}/icu/releases/download/release-{VERSION}/icu4c-{VERSION}-data.zip",
                "9d8b3899096aeb83e4e21ef8a40fec9e03b28db18c48452efac882ce25a91e27"),
    "metaZones.txt": (f"{TZ_FILES}/metaZones.txt",
                      "55ba858327677222e9526acce34db10bee4fed14ccefc9df5b90452ab76f8c61"),
    "timezoneTypes.txt": (f"{TZ_FILES}/timezoneTypes.txt",
                          "18ad140d21818711b882e8536e24a472b9828e5700a6ecdaa0444b34c42eaec0"),
    "zoneinfo64.txt": (f"{TZ_FILES}/zoneinfo64.txt",
                       "c154153a7371a12b3aaa839ca40112ab9aba956be752588134bacae360b37893"),
}  # fmt: skip
OUT = Path(__file__).resolve().parent.parent / "crates/smelt-runtime/data"
HEADER = f"""\
# Locale data from ICU {VERSION} (CLDR 48) and tz {TZ_VERSION}, written by scripts/locale_tables.py.
# Copyright (c) 1991-2025 Unicode, Inc. All rights reserved.
# Distributed under the Unicode License V3: see LICENSE-UNICODE in this directory.
"""

# Joins the texts of one list. No text of the data contains it.
SEP = "|"

# ---------------------------------------------------------------------------
# ICU's resource files
# ---------------------------------------------------------------------------

TOKEN = re.compile(r'//[^\n]*|/\*.*?\*/|"((?:[^"\\]|\\.)*)"|([{},])|([^\s{},"]+)', re.S)
ESCAPE = re.compile(r"\\u([0-9A-Fa-f]{4})|\\(.)")
TYPE = re.compile(r":(alias|table|array|string|int|intvector|table\(nofallback\))$")


def parse(text):
    """The value of a resource file: a table is a dict, an array a list, a text a str."""
    tokens = []
    for match in TOKEN.finditer(text.lstrip("\ufeff")):
        if match[1] is not None:
            tokens.append(("text", ESCAPE.sub(lambda m: chr(int(m[1], 16)) if m[1] else m[2], match[1])))
        elif match[2]:
            tokens.append((match[2], None))
        elif match[3]:
            tokens.append(("word", match[3]))

    def body(at):
        table, items = {}, []
        while tokens[at][0] != "}":
            kind, value = tokens[at]
            if kind == ",":
                at += 1
            elif kind == "{":
                item, at = body(at + 1)
                items.append(item)
            elif tokens[at + 1][0] == "{" and value[0] == ":":
                # A type without a name: an entry of an array.
                item, at = body(at + 2)
                items.append(item)
            elif tokens[at + 1][0] == "{":
                table[TYPE.sub("", value)], at = body(at + 2)
            elif kind == "text":
                at += 1
                while tokens[at][0] == "text":
                    value += tokens[at][1]
                    at += 1
                items.append(value)
            else:
                items.append(value)
                at += 1
        if table:
            return table, at + 1
        alone = len(items) == 1 and tokens[at - 1][0] != ","
        return (items[0] if alone else items), at + 1

    start = next(i for i, token in enumerate(tokens) if token[0] == "{")
    return body(start + 1)[0]


class Icu:
    """ICU's files: `files` maps the names in `FILES` to their bytes."""

    def __init__(self, files):
        self.files = files
        self.zip = zipfile.ZipFile(io.BytesIO(files["icu.zip"]))

    def zone_file(self, name):
        return parse(self.files[f"{name}.txt"].decode("utf-8-sig"))

    def read(self, name):
        return parse(self.zip.read(f"data/{name}.txt").decode("utf-8-sig"))

    def locales(self, folder):
        """Every locale of a folder, as `tag -> table`; a file with no entries is an empty one."""
        out = {}
        for name in sorted(self.zip.namelist()):
            match = re.fullmatch(rf"data/{folder}/([a-z]\w*)\.txt", name)
            if match:
                table = self.read(f"{folder}/{match[1]}")
                out[match[1]] = table if isinstance(table, dict) else {}
        return out


# ---------------------------------------------------------------------------
# The entries of one locale
# ---------------------------------------------------------------------------

# The short name of each calendar in a key.
CALENDARS = {
    "gregorian": "gr", "generic": "ge", "buddhist": "bu", "chinese": "ch", "coptic": "co",
    "dangi": "da", "ethiopic": "et", "ethiopic-amete-alem": "ea", "hebrew": "he", "indian": "in",
    "islamic": "is", "islamic-civil": "ic", "islamic-rgsa": "ir", "islamic-tbla": "it",
    "islamic-umalqura": "iu", "iso8601": "86", "japanese": "ja", "persian": "pe", "roc": "ro",
}  # fmt: skip

# Where a pattern's letters find their names, as `path in a calendar -> letters`.
NAMES = {
    "monthNames/format/abbreviated": "MMM",
    "monthNames/format/wide": "MMMM",
    "monthNames/format/narrow": "MMMMM",
    "monthNames/stand-alone/abbreviated": "LLL",
    "monthNames/stand-alone/wide": "LLLL",
    "monthNames/stand-alone/narrow": "LLLLL",
    "monthPatterns/format/abbreviated": "leapMMM",
    "monthPatterns/format/wide": "leapMMMM",
    "monthPatterns/format/narrow": "leapMMMMM",
    "monthPatterns/stand-alone/abbreviated": "leapLLL",
    "monthPatterns/stand-alone/wide": "leapLLLL",
    "monthPatterns/stand-alone/narrow": "leapLLLLL",
    "monthPatterns/numeric/all": "leapM",
    "dayNames/format/abbreviated": "EEE",
    "dayNames/format/wide": "EEEE",
    "dayNames/format/narrow": "EEEEE",
    "dayNames/stand-alone/abbreviated": "ccc",
    "dayNames/stand-alone/wide": "cccc",
    "dayNames/stand-alone/narrow": "ccccc",
    "eras/abbreviated": "G",
    "eras/wide": "GGGG",
    "eras/narrow": "GGGGG",
    "cyclicNameSets/years/format/abbreviated": "U",
    "AmPmMarkers": "aaaa",
    "AmPmMarkersAbbr": "a",
    "AmPmMarkersNarrow": "aaaaa",
    "DateTimePatterns%atTime": "at",
    "availableFormats": "available",
    "intervalFormats": "interval",
    "appendItems": "append",
}

# The parts of a day a clock time can fall in, in the order of a day-period list.
DAY_PERIODS = ["midnight", "noon", "morning1", "morning2", "afternoon1", "afternoon2",
               "evening1", "evening2", "night1", "night2"]  # fmt: skip

# The fields of a date, as the "append" patterns and the field names call them.
APPEND = ["Era", "Year", "Quarter", "Month", "Week", "Day-Of-Week", "Day", "Hour", "Minute",
          "Second", "Timezone"]  # fmt: skip
FIELDS = ["era", "year", "quarter", "month", "week", "weekday", "day", "dayperiod", "hour",
          "minute", "second", "zone"]  # fmt: skip


def join(values):
    for value in values:
        assert SEP not in value and "\n" not in value, value
    return SEP.join(values)


def at_path(table, path):
    for part in path.split("/"):
        if not isinstance(table, dict):
            return None
        if "%%" not in part and isinstance(table.get(part), str) and table[part].startswith("/LOCALE"):
            return table[part]
        table = table.get(part)
    return table


def as_texts(name, value):
    """One entry's list of texts."""
    if name == "available":
        # `key pattern`; a key with a variant (`Hm%ascii`) is for other uses.
        return [f"{k} {v}" for k, v in value.items() if "%" not in k and isinstance(v, str)]
    if name == "interval":
        fallback = [f"fallback {value['fallback']}"] if "fallback" in value else []
        return fallback + [
            f"{k}/{field} {v}"
            for k, t in value.items()
            if isinstance(t, dict) and "%" not in k
            for field, v in t.items()
            if "%" not in field
        ]
    if name == "append":
        return [value.get(key, "") for key in APPEND]
    if isinstance(value, dict):
        if "leap" in value:
            return [value["leap"]]
        # Eras: numbered, and a locale may name only some of them.
        known = {int(k): v for k, v in value.items() if k.isdigit()}
        return [known.get(i, "") for i in range(max(known, default=-1) + 1)]
    return [value] if isinstance(value, str) else value


def date_entries(table):
    """The entries of a locale's `calendar` and `fields` tables, as `key -> text or @key`."""
    out = {}
    calendars = table.get("calendar", {})
    for calendar, short in CALENDARS.items():
        own = calendars.get(calendar)
        if not isinstance(own, dict):
            continue
        for path, name in NAMES.items():
            value = at_path(own, path)
            if value is None or value == {}:
                continue
            if isinstance(value, str) and value.startswith("/LOCALE/calendar/"):
                other, _, target = value.removeprefix("/LOCALE/calendar/").partition("/")
                # An alias may name a folder above the entry.
                whole = NAMES.get(target) or NAMES[target + path[path.index("/"):]]
                out[f"{short}.{name}"] = f"@{CALENDARS[other]}.{whole}"
            else:
                texts = as_texts(name, value)
                if any(texts):
                    out[f"{short}.{name}"] = join(texts)
        patterns = own.get("DateTimePatterns")
        if isinstance(patterns, str):
            other = CALENDARS[patterns.removeprefix("/LOCALE/calendar/").partition("/")[0]]
            for name in ("time", "date", "glue", "numerals"):
                out[f"{short}.{name}"] = f"@{other}.{name}"
        elif patterns:
            texts = [p if isinstance(p, str) else p[0] for p in patterns]
            out[f"{short}.time"] = join(texts[:4])
            out[f"{short}.date"] = join(texts[4:8])
            out[f"{short}.glue"] = join(texts[-4:])
            # A date pattern may ask for numerals of its own (`hebr`, `y=jpanyear`).
            numerals = ["" if isinstance(p, str) else p[1] for p in patterns[4:8]]
            out[f"{short}.numerals"] = join(numerals)
        for width, letters in (("abbreviated", "B"), ("wide", "BBBB"), ("narrow", "BBBBB")):
            names = at_path(own, f"dayPeriod/format/{width}")
            if isinstance(names, dict):
                out[f"{short}.{letters}"] = join([names.get(key, "") for key in DAY_PERIODS])
    fields = table.get("fields", {})
    names = [fields.get(key, {}) for key in FIELDS]
    names = [n.get("dn", "") if isinstance(n, dict) else "" for n in names]
    for key, name in zip(FIELDS, names):
        if name:
            out[f"field.{key}"] = name
    numbers = table.get("NumberElements", {})
    if isinstance(numbers, dict):
        if "default" in numbers:
            out["digits"] = numbers["default"]
        for system, value in numbers.items():
            symbols = value.get("symbols") if isinstance(value, dict) else None
            if isinstance(symbols, dict):
                for symbol in ("decimal", "minusSign"):
                    if symbol in symbols:
                        out[f"{system}.{symbol.removesuffix('Sign')}"] = symbols[symbol]
    return out


# ---------------------------------------------------------------------------
# What ICU keeps by region or by language
# ---------------------------------------------------------------------------

# ECMA-402's name of a calendar, where it is not ICU's.
ECMA_CALENDAR = {"gregorian": "gregory", "ethiopic-amete-alem": "ethioaa"}


def day_parts(rules):
    """A rule set of `dayPeriods.txt`: a digit for each hour, and whether noon has a name.

    A set that knows the two halves of the day only has `none`.
    """
    if "am" in rules:
        return "none"
    hours = ["?"] * 24
    noon = ""
    for name, rule in rules.items():
        number = DAY_PERIODS.index(name)
        if "at" in rule:
            # ICU has no way to show midnight by its name.
            noon = " noon" if name == "noon" else noon
            continue
        hour, end = (int(rule[edge].partition(":")[0]) for edge in ("from", "before"))
        while hour % 24 != end % 24:
            hours[hour % 24] = str(number)
            hour += 1
    assert "?" not in hours, rules
    return "".join(hours) + noon


def regional_entries(icu, locales):
    """For each locale the calendar, the clock, the week and the parts of the day people there use."""
    data = icu.read("misc/supplementalData")
    usual = {name.rpartition("_")[0]: name for name in icu.read("misc/metadata")["defaultContent"]}
    periods = icu.read("misc/dayPeriods")
    clocks, calendars, weeks = data["timeData"], data["calendarPreferenceData"], data["weekData"]
    out = {}
    for name, table in locales.items():
        # ICU looks the parts of a day up by the name cut short, not by the locale inherited from.
        short = name
        while short and short not in periods["locales"]:
            short = short.rpartition("_")[0]
        out[name] = {"parts": day_parts(periods["rules"][periods["locales"][short or "root"]])}
        if "%%ALIAS" in table:
            continue
        whole = name
        while whole in usual:
            whole = usual[whole]
        language, region = whole.partition("_")[0], whole.rpartition("_")[2]
        if not re.fullmatch(r"[A-Z]{2}|\d{3}", region):
            region = "001"
        clock = clocks.get(f"{language}_{region}") or clocks.get(region) or clocks["001"]
        calendar = (calendars.get(region) or calendars["001"])[0]
        own = {"region": region, "clock": clock["preferred"], "calendar": ECMA_CALENDAR.get(calendar, calendar)}
        # The first day, counted from Sunday as 1, and the days the first week of a year has at least.
        own["week"] = " ".join(weeks.get(region, weeks["001"])[:2])
        out[name].update(own)
    return out


def has_own_times(name, table):
    """Whether ICU takes the locale's listed times for `timeStyle`.

    It puts them together from the locale's other patterns where the data it finds is that of
    another language or region.
    """
    if "no file" in table:
        return False
    def people(name):
        region = name.rpartition("_")[2]
        return name.partition("_")[0], region if re.fullmatch(r"[A-Z]{2}|\d{3}", region) else ""
    (language, region), found = people(name), people(table.get("%%ALIAS", name))
    return language == found[0] and region in ("", found[1])


def era_entries(icu):
    """The first day of each Japanese era."""
    eras = icu.read("misc/supplementalData")["calendarData"]["japanese"]["eras"]
    return {"ja.starts": join([" ".join(eras[str(i)]["start"]) for i in range(len(eras))])}


def digit_entries(icu):
    """The ten digits of every numbering system that writes numbers digit by digit."""
    systems = icu.read("misc/numberingSystems")["numberingSystems"]
    return {f"{k}.digits": v["desc"] for k, v in systems.items() if v["algorithmic"] == "0" and v["radix"] == "10"}


def leave_out_inherited(locales, entries, keys):
    """Drop the entries of `keys` a locale would inherit anyway."""

    def inherited(name, key):
        while name != "root":
            name = parent(name, locales[name])
            if key in entries[name]:
                return entries[name][key]
        return None

    for name in sorted(entries, key=lambda name: -depth(name, locales)):
        for key in keys:
            if name != "root" and inherited(name, key) == entries[name].get(key):
                entries[name].pop(key, None)


def depth(name, locales):
    return 0 if name == "root" else 1 + depth(parent(name, locales[name]), locales)


# ---------------------------------------------------------------------------
# Time zones
# ---------------------------------------------------------------------------

# The ways a pattern can name a zone, as ICU calls them.
ZONE_NAMES = ("ls", "ld", "lg", "ss", "sd", "sg")
ZONE_FORMATS = {"gmtFormat": "gmt", "hourFormat": "gmtHour",
                "regionFormat": "place", "fallbackFormat": "partly"}  # fmt: skip
# V8 takes these names for UTC before it asks ICU, and an offset of nothing for Greenwich.
V8_ZONES = dict.fromkeys(("GMT", "GMT0", "GMT+0", "GMT-0", "Etc/GMT"), "Etc/UTC") | {"+00:00": "Etc/GMT"}
# Names that the tz database once had.
LEFT_TZ = ("Canada/East-Saskatchewan", "US/Pacific-New")
# ICU has no zone file for this locale, and finds that of `sr_ME`, which is written in Latin script.
# It does have a file of its own for the names of countries.
ZONE_PARENTS = {"sr_Cyrl_ME": {"%%Parent": "sr_Latn_ME"}}


def minutes(text):
    """`1977-10-20 23:00` as minutes since 1970."""
    return calendar.timegm(time.strptime(text, "%Y-%m-%d %H:%M")) // 60


def zone_facts(icu):
    """What names a zone in any language: its canonical name, its country, its time's name over the years."""
    types, metas, data = (icu.zone_file(name) for name in ("timezoneTypes", "metaZones", "zoneinfo64"))
    region = dict(zip(data["Names"], data["Regions"]))
    alias = {k.replace(":", "/"): v for k, v in types["typeAlias"]["timezone"].items()}
    canonical = sorted({k.replace(":", "/") for k in types["typeMap"]["timezone"]} - set(alias))
    countries = {}
    for zone in canonical:
        countries.setdefault(region.get(zone, "001"), []).append(zone)
    alias |= V8_ZONES
    out = {f"alias.{old}": new for old, new in alias.items()}
    for zone in canonical:
        country = region.get(zone, "001")
        if country != "001":
            # The zone a country's own name stands for.
            main = len(countries[country]) == 1 or metas["primaryZones"].get(country) == zone
            out[f"country.{zone}"] = country + (" main" if main else "")
        spans = metas["metazoneInfo"].get(zone.replace("/", ":"))
        if spans:
            # `name from to`, the two in minutes since 1970.
            if isinstance(spans, str) or spans[1:] and isinstance(spans[1], str) and spans[1][:1].isdigit():
                spans = [spans]
            spans = [span if isinstance(span, list) else [span] for span in spans]
            out[f"time.{zone}"] = join([" ".join([s[0], *(str(minutes(t)) for t in s[1:])]) for s in spans])
    for name, zones in metas["mapTimezones"].items():
        out[f"zones.{name}"] = " ".join(f"{country}:{zone}" for country, zone in zones.items())
    for name, zone in zip(data["Names"], data["Zones"]):
        # A zone that ICU leaves on summer time for good: the minute from which it is.
        if isinstance(zone, dict) and "finalRule" not in zone and name in canonical:
            last = int(zone["typeMap:bin"][-2:], 16) if zone.get("typeMap:bin") else 0
            if zone["typeOffsets"][2 * last + 1] != "0":
                out[f"summer.{name}"] = str(int(zone["trans"][-1]) // 60)
    return out, {country for country in countries if country != "001"}


def type_entries(icu):
    """The values after `-u-` and `-t-` that have another name now: `type.<key>.<old> -> new`."""
    data = icu.read("misc/keyTypeData")
    keys = {old: new or old for old, new in data["keyMap"].items()}
    out = {}
    for key, types in data["typeMap"].items():
        out |= {f"type.{keys.get(key, key)}.{old}": new for old, new in types.items() if new} if isinstance(types, dict) else {}
    for key, types in (data["bcpTypeAlias"] | icu.zone_file("timezoneTypes")["bcpTypeAlias"]).items():
        out |= {f"type.{key}.{old}": new for old, new in types.items()} if isinstance(types, dict) else {}
    # A name that no tag can have needs no entry.
    return {key: new for key, new in out.items() if all(3 <= len(part) <= 8 for part in key.split(".", 2)[2].split("-"))}


def old_zones(icu):
    """The zones that Node has and the tz database does not: the zone each one is, or its rule as POSIX writes it."""
    types, data = icu.zone_file("timezoneTypes"), icu.zone_file("zoneinfo64")
    in_tz = {name.replace(":", "/") for part in ("typeMap", "typeAlias") for name in types[part]["timezone"]}
    names, lines = data["Names"], []
    for name, zone in zip(names, data["Zones"]):
        if name.startswith("SystemV/"):
            rule = name.partition("/")[2]
            lines.append((name, rule + (",M4.5.0,M10.5.0" if "finalRule" in zone else "")))
        elif isinstance(zone, str) and (name not in in_tz or name in LEFT_TZ):
            lines.append((name, names[int(zone)]))
    entries = "".join(f'    ("{name}", "{zone}"),\n' for name, zone in lines)
    return OUT.parent / "src/runtime/zone_old_names.rs", f"""\
{HEADER.replace("#", "//").replace("in this directory", "in crates/smelt-runtime/data")}
// @smelt:item SMELT_OLD_ZONES when zone_rules
/// The zones that Node has and the tz database does not, each with the zone it is or with its rule.
const SMELT_OLD_ZONES: [(&str, &str); {len(lines)}] = [
{entries}];
// @smelt:item-end
"""


def zone_entries(table, regions, countries):
    """The entries of a locale's names for zones and for the countries that have one."""
    out = {}
    strings = table.get("zoneStrings", {})
    for key, value in strings.items() if isinstance(strings, dict) else ():
        if key in ZONE_FORMATS:
            out[ZONE_FORMATS[key]] = value
        elif isinstance(value, dict):
            name = key.removeprefix("meta:").replace(":", "/")
            for kind in (*ZONE_NAMES, "ec"):
                if kind in value:
                    # Three empty-set signs say that the locale has no name, whatever its parent has.
                    out[f"{'city' if kind == 'ec' else kind}.{name}"] = value[kind].replace("\u2205\u2205\u2205", "")
    names = regions.get("Countries", {})
    for country, name in names.items() if isinstance(names, dict) else ():
        if country in countries:
            out[f"name.{country}"] = name
    return out


# ---------------------------------------------------------------------------
# Tables
# ---------------------------------------------------------------------------


def tag(name):
    return name.replace("_POSIX", "-u-va-posix").replace("_", "-")


def parent(name, table):
    """The locale a locale inherits from, or the one it is another name of."""
    explicit = table.get("%%ALIAS") or table.get("%%Parent")
    if explicit:
        return explicit
    return name.rpartition("_")[0] or "root"


def base36(number):
    digits = "0123456789abcdefghijklmnopqrstuvwxyz"
    return (base36(number // 36) if number > 35 else "") + digits[number % 36]


def write_table(name, locales, entries):
    """`locales`: name -> ICU table; `entries`: name -> {key: text}."""
    strings = sorted({text for own in entries.values() for text in own.values() if text[:1] != "@"})
    keys = sorted({key for own in entries.values() for key in own})
    number = {text: base36(i) for i, text in enumerate(strings)}
    place = {key: i for i, key in enumerate(keys)}
    lines = [HEADER, "strings\n", *(f"{text}\n" for text in strings), "keys\n", *(f"{key}\n" for key in keys)]
    lines.append("locales\n")
    # In the order of the tags, which is not the order of ICU's names.
    for locale in sorted(entries, key=tag):
        cells = [tag(locale), "-" if locale == "root" else tag(parent(locale, locales[locale]))]
        last = None
        for key in sorted(entries[locale]):
            text = entries[locale][key]
            value = "@" + base36(place[text[1:]]) if text[:1] == "@" else number[text]
            cells.append(value if last is not None and place[key] == last + 1 else f"{base36(place[key])}:{value}")
            last = place[key]
        lines.append(" ".join(cells) + "\n")
    return OUT / name, "".join(lines)


def tables(icu):
    locales = icu.locales("locales")
    # Two locales whose names are no language tags: their calendars have tags of their own.
    # And two that Node does not have: it takes `nb` for them, which says the same.
    locales = {name: table for name, table in locales.items() if "TRADITIONAL" not in name and name not in ("nb_NO", "nb_SJ")}
    # V8 takes the name without the script too. It has the data of the language, or of the region's
    # script where that is not the language's usual one.
    for name in sorted(locales):
        match = re.fullmatch(r"([a-z]+)_[A-Z][a-z]{3}_(\w+)", name)
        language, short = match and match[1], match and f"{match[1]}_{match[2]}"
        if match and short not in locales:
            locales[short] = {"%%Parent": {"kk_CN": "kk_Arab", "ku_IQ": "root"}.get(short, language), "no file": True}
    entries = {name: {} if "%%ALIAS" in table else date_entries(table) for name, table in locales.items()}
    regional = regional_entries(icu, locales)
    regions_used = {name: {"region": own.pop("region")} for name, own in regional.items() if "region" in own}
    for name, own in regional.items():
        entries[name].update(own)
    for name, table in locales.items():
        if not has_own_times(name, table):
            entries[name]["time.own"] = "no"
    entries["root"].update(digit_entries(icu) | era_entries(icu) | type_entries(icu))
    leave_out_inherited(locales, entries, ("calendar", "clock", "week", "parts"))
    yield write_table("dates.txt", locales, entries)

    zones, regions = icu.locales("zone"), icu.locales("region")
    facts, countries = zone_facts(icu)
    entries = {name: zone_entries(zones.get(name, {}), regions.get(name, {}), countries) for name in locales}
    entries["root"].update(facts)
    for name, own in regions_used.items():
        entries[name].update(own)
    leave_out_inherited(locales, entries, ("region",))
    for name in ZONE_PARENTS:
        entries[name] |= {key: text for key, text in entries["sr"].items() if key.startswith("name.")}
    yield write_table("zones.txt", locales | ZONE_PARENTS, entries)
    yield old_zones(icu)


def fetch(name, downloads):
    """The bytes of a pinned file."""
    url, expected = FILES[name]
    kept = downloads and downloads / name
    if kept and kept.exists():
        data = kept.read_bytes()
    else:
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read()
    found = hashlib.sha256(data).hexdigest()
    if found != expected:
        sys.exit(f"the hash of {name} is {found}, not {expected}")
    if kept and not kept.exists():
        kept.parent.mkdir(parents=True, exist_ok=True)
        kept.write_bytes(data)
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__.partition("\n")[0])
    parser.add_argument("--downloads", type=Path, help="a directory that keeps the fetched files")
    parser.add_argument("--check", action="store_true", help="compare instead of writing")
    args = parser.parse_args()
    files = {name: fetch(name, args.downloads) for name in FILES}
    stale = []
    for path, text in tables(Icu(files)):
        if not args.check:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        elif not path.exists() or path.read_text(encoding="utf-8") != text:
            stale.append(path.name)
    if stale:
        sys.exit(f"not what scripts/locale_tables.py writes: {', '.join(stale)}")


if __name__ == "__main__":
    main()
