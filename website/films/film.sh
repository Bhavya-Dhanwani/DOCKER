#!/bin/sh
# Films every shot in Blender: renders/<shot>/0001.jpg and on. Stop it whenever; it carries on where it was.
# BLENDER is the program, if it is not on the path.
cd "$(dirname "$0")" || exit 1
mkdir -p renders/tmp
# Blender's temporary files stay here
TMPDIR="$PWD/renders/tmp"
command -v cygpath >/dev/null && TMPDIR=$(cygpath -m "$TMPDIR")
export TMPDIR TEMP="$TMPDIR" TMP="$TMPDIR"
npx rolldown whale.ts --file renders/whale.mjs --format esm --platform node
(cd renders && node whale.mjs)
# a shot that falls over is taken up again. On Windows ARM, Vulkan lights some frames wrongly; OpenGL does not
for shot in ${*:-heavy breach containers builds compose networks kubernetes images api end}; do
  for try in 1 2 3 4 5 6 7 8; do
    [ -f "renders/$shot/0096.jpg" ] && break
    "${BLENDER:-blender}" --gpu-backend opengl -b --factory-startup -P shots.py -- "$shot" >"renders/$shot.log" 2>&1
  done
  [ -f "renders/$shot/0096.jpg" ] || echo "$shot failed: see renders/$shot.log"
done
