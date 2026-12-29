import datetime as dt
from datetime import datetime, timezone
from zoneinfo import ZoneInfo

rome = ZoneInfo("Europe/Rome")
for text in [
    "2024-03-31T01:15:00.123456",
    "2024-10-27T01:30:00Z",
    "2024-01-01T00:15:00+05:30",
]:
    stamp = datetime.fromisoformat(text)
    if stamp.tzinfo is None:
        stamp = stamp.replace(tzinfo=timezone.utc)
    local = stamp.astimezone(rome)
    print(local.isoformat(), repr(local.tzinfo))
    plain = local.replace(tzinfo=None, microsecond=0)
    print(plain.isoformat(sep=" "), repr(plain))
    print(plain.replace(tzinfo=local.tzinfo).isoformat())

base = dt.datetime.fromisoformat("2024-03-31T02:30:00")
print(base.replace(tzinfo=dt.timezone.utc).isoformat())
print(base.replace(tzinfo=local.tzinfo).isoformat())
for microsecond in [-1, 42, 999999, 1000000]:
    try:
        print(base.replace(microsecond=microsecond).isoformat())
    except ValueError:
        print("invalid microsecond")
