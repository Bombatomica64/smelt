#!/bin/bash
# build.sh <crate>... : one build at a time through the shared queue; binaries go to x/
~/scratch/smelt/sem bash ~/scratch/ownership-ceiling/tools/inner.sh "$@"
