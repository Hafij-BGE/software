#!/bin/sh
# Runs inside flatpak-builder: puts the unpacked .deb (usr/) into /app.
set -eu
ID=io.github.HafijBGE.CraftSuite
cp -a usr/. /app/
# The .deb's own updater installs .deb files with apt; a Flatpak is updated as a Flatpak.
rm -f /app/bin/craft-suite-update
# The programs look for their shared files (fonts, templates, Markd) in /usr/share/craft-suite;
# here they are in /app/share/craft-suite. Same length, so the paths are swapped in place.
for f in /app/bin/*; do
  perl -pi -e 's{/usr/share/craft-suite}{/app/share/craft-suite}g' "$f"
done
# Flatpak only exports desktop entries and icons named after the app id.
cd /app/share/applications
for f in craft-suite*.desktop; do
  case "$f" in
    craft-suite.desktop) new="$ID.desktop" ;;
    *) new="$ID.${f#craft-suite-}" ;;
  esac
  sed -e "s/^Icon=craft-suite-\(.*\)$/Icon=$ID.\1/" -e "s/^Icon=craft-suite$/Icon=$ID/" "$f" > "$new"
  rm "$f"
done
cd /app/share/icons/hicolor
for d in */apps; do
  for f in "$d"/*; do
    b=${f##*/}
    case "$b" in
      craft-suite.*) mv "$f" "$d/$ID.${b#craft-suite.}" ;;
      craft-suite-*) mv "$f" "$d/$ID.${b#craft-suite-}" ;;
      *) rm "$f" ;; # the upstream app names (ai.storyteller.*): not this app's to export
    esac
  done
done
