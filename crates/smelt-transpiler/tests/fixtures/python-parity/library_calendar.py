import datetime as dt
from datetime import date, timedelta
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

zone = ZoneInfo("Europe/Rome")
print(zone.key, str(zone), repr(zone))
start = dt.date.fromisoformat("2024-02-28")
step = dt.timedelta(days=1)
tomorrow = start + step
print(tomorrow.isoformat(), tomorrow.year, tomorrow.month, tomorrow.day)
print((tomorrow + step).isoformat(), (start - step).isoformat())
print(dt.date.fromisoformat("2020-W53-7").isoformat())
print(dt.date(2024, 1, 1).isoformat(), dt.timedelta(weeks=2, days=-1).days)
for stamp in ["2023-02-29", "2024-01- 1", "2024-W01", "20240229"]:
    try:
        print(dt.date.fromisoformat(stamp).isoformat())
    except ValueError:
        print("invalid date")
try:
    print((date(9999, 12, 31) + step).isoformat())
except OverflowError:
    print("overflow")
try:
    ZoneInfo("Unknown/Nowhere")
except ZoneInfoNotFoundError:
    print("unknown zone")


def windows(start, stop):
    current = start
    while current < stop:
        following = current + timedelta(days=1)
        yield current, following
        current = following


for first, last in windows(date(2024, 2, 28), date(2024, 3, 2)):
    print(first.isoformat(), last.isoformat())
