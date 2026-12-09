# Virus scanning for brush uploads: ClamAV (S21-T05)

Every community-brush upload is streamed to ClamAV's daemon (`clamd`) before the converter
reads it (`apps/web/src/lib/server/clamav.ts`). The site **fails closed**:

| Situation | What the uploader sees |
|---|---|
| clamd says `OK` | the upload goes on to the converter |
| clamd finds something | refused, naming what was found; the account gets a severe strike |
| no scanner set up, clamd down, too slow (60 s), an answer that isn't a clear `OK` | "Uploads can’t be checked for viruses right now" (503) |
| signatures older than 3 days | the same: freshclam has stopped updating |

While uploads are on, the site checks clamd every hour and tells the owner once a day
(`BRUSH_NOTIFY_URL`) while it's down or stale.

## Install (Debian/Ubuntu server)

```
sudo apt install clamav-daemon clamav-freshclam
```

In `/etc/clamav/clamd.conf`:

```
LocalSocket /run/clamav/clamd.ctl
# the biggest upload is 50 MB (a subscriber's); clamd's default is 25 MB
StreamMaxLength 60M
ScanArchive yes
```

Let the site's user reach the socket (add it to the `clamav` group), then
`sudo systemctl enable --now clamav-freshclam clamav-daemon`.

In the site's `.env`:

```
CLAMD_SOCKET=/run/clamav/clamd.ctl
```

(or `CLAMD_HOST=127.0.0.1` and `CLAMD_PORT=3310` for TCP: never expose clamd beyond
localhost).

## Check it

```
# the EICAR test file inside a zip must be found (ClamAV opens archives)
printf 'X5O!P%%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*' > /tmp/eicar.txt
cd /tmp && zip -q eicar.zip eicar.txt && clamdscan --stream eicar.zip   # → FOUND
sudo systemctl stop clamav-daemon     # uploads now answer 503, never skip the scan
sudo systemctl start clamav-daemon
```

clamd takes about 1–1.5 GB of memory with the full signature set.
