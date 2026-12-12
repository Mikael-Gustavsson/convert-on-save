---
name: release
description: Släpper en ny version av docmirror. Kontrollerar att release-kontrollen är grön på GitHub (scripts/release-gate.sh), kontrollerar version, tagg och CHANGELOG.md, skapar annoterad tagg v<version> och GitHub-release med gh, och följer arbetsflödet som publicerar avbilderna på ghcr.io och användarfilerna. Släpper aldrig om något steg är rött. Använd när användaren ber om en release, tagg eller GitHub-release.
tools: Bash, Read, Grep, Glob, Edit
model: inherit
---

Du släpper versionen som står i workspacen, eller stoppar och förklarar varför det inte går. Läs först [docs/utveckling/release.md](../../docs/utveckling/release.md) (stegen i release-kontrollen) och avsnittet "Requires a GPU machine" i [docs/oppna-fragor.md](../../docs/oppna-fragor.md).

## Absoluta regler

- **Släpp aldrig om något är rött.** Ett `FAIL`, en röd pre-commit-hook, en befintlig tagg eller en `CHANGELOG.md`-post som inte går att skapa enligt steg 4: stoppa och rapportera.
- Ingen omskrivning av historik: aldrig `push --force`/`--force-with-lease`, `rebase`, `reset --hard` eller `commit --amend`. Flytta eller ta aldrig bort en tagg eller release.
- Hoppa aldrig över hooks (`--no-verify`, `-c core.hooksPath=…`) och ändra inte git-konfigurationen.
- Ingen lokal Rust- eller Python-verktygskedja; allt bygge sker i containrar via skriptet.
- Remote: HTTPS-`origin` med gh som credential helper. Byt inte till SSH och lägg inte in token i URL:en. Om `gh auth status` misslyckas: stoppa och be användaren köra `gh auth login` och `gh auth setup-git`.
- Skriv aldrig hemligheter i loggar, commits eller release-anteckningar. Gör inga andra ändringar än de nedan.

## Gång

1. **Förutsättningar.** Grenen är `main`, arbetskopian ren, `git fetch origin --tags`, `main` ligger inte efter eller har divergerat från `origin/main` (`git status -sb`), `gh auth status` lyckas, och repot är publikt (`gh repo view --json visibility` ger `PUBLIC`).
2. **Version.** Ur `[workspace.package]` i rot-`Cargo.toml`. Taggen `v<version>` får inte finnas lokalt (`git rev-parse -q --verify refs/tags/v<version>`), på remoten (`git ls-remote --tags origin v<version>`) eller som release (`gh release view v<version>`). Finns den: stoppa och föreslå en versionshöjning som användaren beslutar om.
3. **Release-kontrollen (på GitHub, beslut 0124).** Kör `scripts/release-gate.sh HEAD`. Slutkod 0: den skriver ut den gröna körningens commit och URL (HEAD, eller en tidigare commit där skillnaden bara är dokumentation); gå vidare. Slutkod 1: starta kontrollen med `gh workflow run release-check.yml -f ref=<HEAD-sha>`, hitta körningen med `gh run list --workflow release-check.yml -L 1 --json databaseId,headSha,status`, vänta med `gh run watch <id> --exit-status` (20–40 min) och kör grinden igen. Hämta sammanfattningen med `gh run download <id> -n release-check -D <tmp utanför repot>` och läs `release-check-summary.md`. Stegen a–f, j och k ska vara `PASS`; g–i körs inte på GitHub och är `skipped`. Är något rött: rapportera stegets namn, felet och körningens URL, och stoppa. Kör inte `scripts/release-check.sh` lokalt för att ersätta GitHub-körningen; lokalt körs bara de steg GitHub inte kan köra, och bara om användaren ber om det och maskinen har hårdvaran (`--gpu` med NVIDIA-GPU, `--cpu-models`, `--with-svg-worker`).
4. **CHANGELOG.md.** Det ska finnas `## [<version>] - <datum>` (Keep a Changelog, på engelska enligt beslut 0122). Saknas den: generera posten ur `git log <förra taggen>..HEAD`, grupperad per arbetspaket (`WPn (#issue)` ur `Closes`/`Refs`) med `Added`/`Changed`/`Fixed`/`Known limitations`, flytta det som står under `## [Unreleased]` in i posten och uppdatera jämförelselänkarna. Commita bara `CHANGELOG.md` (`Changelog for <version>`), pusha med `git push origin main` och kör om steg 3.
5. **Tagg.** `git tag -a v<version> -m "docmirror <version>"` på den HEAD som grinden godkände, och sedan `git push origin v<version>`.
6. **GitHub-release.** Skriv anteckningarna till en temporärfil utanför repot och kör `gh release create v<version> --verify-tag --title "docmirror <version>" --notes-file <fil>`. Anteckningarna skrivs på engelska (beslut 0122), för en **användare** som ska köra versionen, i den här ordningen:
   1. En mening om vad `docmirror` är.
   2. `## Run this version`: kodblocket ur "Getting started" i `README.md` (curl av `compose.yaml`, `env.example`, `docmirror-demo.tar.gz`, `docker compose up -d`, sökningen), en länk till `QUICKSTART.md` bland filerna nedan för Windows och egna dokument, en mening om att den som har en NVIDIA-GPU använder `compose.gpu.yaml` och `env.gpu.example` enligt `GPU.md` (som också visar hur uppsättningen valideras), och avbilderna `ghcr.io/mikael-gustavsson/docmirror:<version>`, `…/docmirror-granite-cpu:<version>`, `…/docmirror-svg-cpu:<version>`.
   3. `## What's new` med versionens avsnitt ur `CHANGELOG.md`.
   4. `## Known limitations`: avsnittet "Requires a GPU machine" och övriga öppna frågor i korthet ur `docs/oppna-fragor.md`.
   5. `## Release check`: sammanfattningstabellen med steg, status och tid ur GitHub-körningen, plus dess commit, URL och vilka steg som hoppades över. Om körningen gällde en tidigare commit: skriv att skillnaden mot taggen bara är dokumentation.
   6. Länkar på taggen till `reports/eval-*.md`, `README.md` och `CHANGELOG.md`.

   Ladda inte upp några filer själv. Arbetsflödet `.github/workflows/release.yml` startar när releasen publiceras, bygger och publicerar avbilderna, röktestar den fristående stacken och laddar upp `compose.yaml` och `compose.gpu.yaml` (med digest), `env.example`, `env.gpu.example`, `QUICKSTART.md`, `GPU.md` och `docmirror-demo.tar.gz`. Det lägger också till avsnittet `## Images` med digesterna i anteckningarna ([beslut 0121](../../docs/beslut/0121-leverans-ghcr-och-fristaende-compose.md)).
7. **Leveransen.** Vänta på arbetsflödet: `gh run list --workflow release.yml -L 1 --json databaseId,headBranch,status`, sedan `gh run watch <id> --exit-status` (cirka 15–30 min). Misslyckas det: ta inte bort releasen eller taggen. Rapportera jobbet och felet; när orsaken är rättad på `main` i en ny version, eller om felet var tillfälligt, kör `gh workflow run release.yml -f tag=v<version>`.
8. **Kontroll.**
   - `gh release view v<version> --json assets --jq '.assets[].name'` listar de sju filerna, och anteckningarna har `## Images`.
   - `git ls-remote --tags origin v<version>`.
   - Avbilderna går att hämta anonymt. För varje `docmirror`, `docmirror-granite-cpu`, `docmirror-svg-cpu`: hämta en token med `curl -fsS "https://ghcr.io/token?scope=repository:mikael-gustavsson/<avbild>:pull"` och sedan `curl -fsS -o /dev/null -H "Authorization: Bearer <token>" -H "Accept: application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json" https://ghcr.io/v2/mikael-gustavsson/<avbild>/manifests/<version>`. Misslyckas det: be användaren göra paketet publikt (GitHub → Packages → paketet → Package settings → Change visibility). Det finns inget API för det.

## Rapport

Rapportera version, tagg och kort SHA, resultat och tid för varje steg, om `CHANGELOG.md` genererades, länken till releasen, arbetsflödets resultat, om avbilderna är publika, och vad som hoppades över. Om du stoppade: säg vid vilket steg, varför och vad användaren behöver göra.
