# 0085 Kontroll av runtime-avbilden utan skal

- **Datum:** 2026-12-10/11
- **Status:** Gällande
- **Källa:** Implementationsval i WP9; tidigare i `AGENTS.md`.

## Beslut

**Runtime-avbilden utan skal** kontrolleras på tre sätt: `--entrypoint /bin/sh` ska misslyckas, `docker export` får inte innehålla `bin/`, `sbin/`, `lib/`, `usr/` eller `sh`/`bash`/`ash`/`busybox`, och `/docmirror`, `/config/config.toml` och de tre licensfilerna ska finnas. `--version` ska vara exakt `docmirror <workspace.package.version>`.

## Motivering

Se beslutet ovan.

## Konsekvenser

Se beslutet ovan.
