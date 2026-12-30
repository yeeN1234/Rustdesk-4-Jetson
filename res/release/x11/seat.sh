#!/bin/sh
# Session info for the one disposable virtual desktop in this container.
case "$*" in
  *"-p Type"*) echo 'Type=x11';;
  *"-p State"*) echo 'State=active';;
  *"-p Active"*) echo 'Active=yes';;
  *"-p Name"*) echo 'Name=demo';;
  *"-p User"*) echo 'User=2928';;
  *"-p Display"*) echo "Display=$DISPLAY";;
  *"-p LockedHint"*) echo 'LockedHint=no';;
  *show-session*) printf "User=2928\nName=demo\nState=active\nSeat=seat0\nType=x11\nActive=yes\nLockedHint=no\nDisplay=%s\n" "$DISPLAY";;
  ""|list-sessions*) echo '1 2928 demo seat0 tty1';;
  *) exit 1;;
esac
