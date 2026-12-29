from datetime import datetime
from zoneinfo import ZoneInfo

rome = ZoneInfo("Europe/Rome")
for text in [
    "2024-03-31T00:59:59.999999Z",
    "2024-03-31T01:00:00+00:00",
    "2024-10-27T00:30:00Z",
    "2024-10-27T01:30:00Z",
    "2024-02-29 01:02:03.000042+05:30",
    "20241231T235959-0330",
]:
    stamp = datetime.fromisoformat(text)
    local = stamp.astimezone(rome)
    print(repr(stamp), repr(local))
    print(local.isoformat(sep=" "), local.date().isoformat())
    print(local.astimezone(ZoneInfo("UTC")).isoformat(timespec="milliseconds"))

for value in ["2024-02-29", "2024-01-01T12:34", "2024-02-30", "2024-01-01T25:00"]:
    try:
        print(datetime.fromisoformat(value).isoformat())
    except ValueError:
        print("invalid timestamp")

naive = datetime.fromisoformat("2024-01-02T03:04:05.123456789")
for precision in ["auto", "hours", "minutes", "seconds", "milliseconds", "microseconds"]:
    print(naive.isoformat(" ", timespec=precision))

try:
    print(naive.isoformat("two"))
except TypeError:
    print("invalid separator")
