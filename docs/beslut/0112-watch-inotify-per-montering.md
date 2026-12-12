# 0112 watch: polling överallt, inotify där monteringen stöder det

- **Datum:** 2026-12-11
- **Status:** Gällande
- **Källa:** Beslut WP11 (underlag `docs/utredning-bevakning.md`); tidigare i `AGENTS.md`.

## Beslut

**Mål:** Linux-värdar och Docker Desktop. Polling fungerar överallt. inotify används bara där monteringen stöder det: `watch::mountinfo` läser filsystemstypen för `/src` ur `/proc/self/mountinfo`. ext2–4, xfs, btrfs, tmpfs, overlay och zfs ger ja. 9p, drvfs, virtiofs, cifs/smb3, nfs och fuse ger nej, och då pollas det bara. `events = auto|on|off` (`--events`, `DOCMIRROR_WATCH_EVENTS`): `auto` följer monteringen, `on` försöker alltid och `off` stänger av.

## Motivering

inotify fungerar inte över 9p, drvfs, nätverksfilsystem m.fl.

## Konsekvenser

Se beslutet ovan.
