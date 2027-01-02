"""Paths given as literals, in a program that needs nothing else of a `str`."""

import shutil

shutil.rmtree("no such folder", ignore_errors=True)
try:
    shutil.copyfile("no such file", "a copy")
except FileNotFoundError as error:
    print(error)
try:
    shutil.rmtree("no such folder")
except FileNotFoundError as error:
    print(error)
try:
    shutil.copy("no such file", "a copy")
except FileNotFoundError as error:
    print(error)
