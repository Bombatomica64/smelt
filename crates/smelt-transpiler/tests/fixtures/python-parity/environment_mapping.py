import os as system
from os import environ as settings


def read(key: str) -> str | None:
    return system.environ.get(key)


def local(system: dict[str, str]) -> str:
    return system["environ"]


def configure() -> None:
    key = "SMELT_PARITY_CONFIG_19456"
    print(read(key))
    print(settings.get(key, "missing"))
    settings[key] = ""
    print(read(key) == "")
    system.environ[key] = "Málaga"
    print(settings[key])
    print(read(key))
    print(local({"environ": "local"}))


configure()
