# 0125 Release-kontrollen på GitHub bygger med cache

- **Datum:** 2026-12-14
- **Status:** Gällande. Kompletterar [0124](0124-release-kontroll-pa-github.md).
- **Källa:** Användaren, efter att release-kontrollen tagit 27 min på GitHub: byggstegen ska återanvändas utan att någon validering försvinner (2026-12-14).

## Bakgrund

Den första gröna körningen på GitHub (`942c824`) tog cirka 27 min. Steg c (`docker build` av lint, test, runtime och mock-openai) tog 1079 s, alltså 65 %. Där byggdes allt utan cache: cargo-chef och cargo-about installerades, beroendena kompilerades och licenstexterna genererades på nytt. `ci.yml` bygger samma tre mål med Buildx och GitHub-cachen (`type=gha`) på cirka 8 min. Steg d tog 373 s, varav cirka 4 min var en kall kompilering av testbinärerna i cargo-volymerna. Stegen som testar produkten (e, f, j och k) tog tillsammans cirka 3 min.

## Beslut

- **`release-check.yml` bygger avbilderna själv** med `docker/build-push-action`, före skriptet: målen `lint` och `test` och `runtime` (laddas som `docmirror:release`) läser cachen från `ci.yml`:s scope (`lint`, `test`, `runtime`, bara `cache-from`). `mock-openai` (laddas som `docmirror-mock-openai:release`) har ett eget scope som arbetsflödet också skriver.
- **`scripts/release-check.sh --prebuilt`**: steg c bygger inget, men kräver att `docmirror:release` och `docmirror-mock-openai:release` finns, och gör alla kontroller av runtime-avbilden som förut (`--version`, `--help`, `healthcheck`, användare 65532, inget skal, licensfilerna). Utan flaggan bygger skriptet som förut; lokalt är inget ändrat.
- **Lint och test byggs fortfarande i release-check.yml**, inte bara i `ci.yml`. En grön release-kontroll täcker därmed lint och test för samma commit, och `release-gate.sh` behöver inte kräva en grön `ci`-körning. Det hade varit ett problem eftersom `ci` avbryter tidigare körningar på samma ref vid nya pushar (`cancel-in-progress`).

## Vad som inte ändras

- Ingen kontroll tas bort. Ett cachat lager är byte för byte samma som ett nybyggt (nyckeln är Dockerfile-raden, de kopierade filerna och basavbildens digest).
- Det som försvinner är det kalla bygget i steg c. Det fångade fel som bara syns utan cache, till exempel att en nedladdning i Dockerfilen (`apk add`, `cargo install`) inte längre fungerar. `release.yml` har egna cache-scope (`release-<namn>`) som kan vara varma från föregående release, så ett kallt bygge är inte garanterat där heller. GitHub tar bort cacheposter som inte använts på 7 dagar, så i praktiken byggs allt från noll ganska ofta ändå. Ett sådant fel gäller nedladdningar, inte koden, och stoppar bygget i stället för att ge en felaktig avbild.

## Konsekvenser

- Steg c på GitHub tar sekunder; byggtiden flyttas till arbetsflödets byggsteg och blir ungefär som i `ci` (cirka 8 min) när cachen är varm.
- Kompileringen av testbinärerna i steg d (cirka 4 min) är kvar. Den sker i cargo-volymer som inte överlever mellan körningar; se [öppna frågor](../oppna-fragor.md).
- Lint och test byggs två gånger per push till `main` (i `ci` och här), parallellt. Det kostar Actions-minuter men inte väntetid.
