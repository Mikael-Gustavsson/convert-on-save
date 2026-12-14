# AGENTS.md – scripts/

Syfte: `release-check.sh`, kontrollerna före en release (PRD avsnitt 10), som körs på GitHub av `.github/workflows/release-check.yml`, och `release-gate.sh`, som avgör om en commit har en grön körning där (beslut 0124). Stegen a–k och flaggorna står i skripthuvudet och i [docs/utveckling/release.md](../docs/utveckling/release.md). Reglerna i [rotens AGENTS.md](../AGENTS.md) gäller också.

## Regler

- **POSIX sh**, ska fungera i Git Bash på Windows och i sh på Linux. Kräver bara docker (BuildKit), docker compose v2 och git.
- Stanna vid första fel. Sammanfattning till `<tmp>/release-check-summary.md` och loggar per steg i `<tmp>/logs/`.
- Allt körs i ett eget compose-projekt `docmirror-rc-<pid>` med ett genererat överlägg (`<tmp>/compose.release.yaml`): taggarna `docmirror:release` och `docmirror-mock-openai:release`, så att användarens `:local`-taggar inte rörs. `trap` städar containrar, nätverk, volymer och arbetskataloger.
- Cachevolymerna `docmirror_cargo-*` återanvänds (`external`) och får inte tas bort.
- Git Bash: `MSYS_NO_PATHCONV=1`, värdsökvägar via `cygpath -m` (`host_path`). Linux: `docmirror` körs som anroparens uid:gid.
- Ett nytt steg får en bokstav, en flagga om det är långsamt eller kräver hårdvara, och en rad i skripthuvudet och i [docs/utveckling/release.md](../docs/utveckling/release.md).

## Uppgift → läs detta

| Uppgift | Läs |
|---|---|
| Varför skriptet ser ut som det gör | [0084](../docs/beslut/0084-release-check-skript.md), [0086](../docs/beslut/0086-gpu-detektering.md), [0085](../docs/beslut/0085-runtime-utan-skal.md) |
| Steg i (`--cpu-models`) | [0111](../docs/beslut/0111-release-check-cpu-models.md) |
| Release-agenten | [0090](../docs/beslut/0090-release-agenten.md) |
| Kontrollen på GitHub, `release-gate.sh` | [0124](../docs/beslut/0124-release-kontroll-pa-github.md) |
| `--prebuilt`, byggcachen på GitHub | [0125](../docs/beslut/0125-release-kontroll-med-byggcache.md) |
| Steg k (den fristående stacken), publicering | [0121](../docs/beslut/0121-leverans-ghcr-och-fristaende-compose.md) |
| Senaste resultat | [docs/resultat.md](../docs/resultat.md) (WP9) |

```sh
scripts/release-check.sh --allow-dirty            # snabbaste fullständiga körningen
scripts/release-check.sh --allow-dirty --watch --cpu-models
```
