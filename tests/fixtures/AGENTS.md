# AGENTS.md – tests/fixtures

Syfte: testkorpusen, sökfrågorna och de inspelade Docling-svaren som testerna och `evaluate` använder. Fullständig beskrivning av varje fil: [tests/fixtures/README.md](README.md). Reglerna i [rotens AGENTS.md](../../AGENTS.md) gäller också.

## Regler

- **All testdata är syntetisk** (NFR-09). Inga personuppgifter.
- **Ändra korpus och frågor bara i `tools/fixtures/gen_corpus.py`**, aldrig i de genererade filerna i `corpus/` eller `questions.jsonl`. Generera om med `docker compose --profile dev run --rm fixtures`; två körningar ska ge byte-identiska filer.
- `docling-responses/` och `probe-inputs/` är inspelade svar och indata från Steg 0 och senare; rör dem inte. Nya svar läggs till med beskrivning i README:n.
- Filnamn som bara skiljer i skiftläge eller NFC/NFD checkas inte in; testerna skapar dem i Linux-containern.
- `.md`-filer här kommer med i byggkontexten (`!tests/fixtures/**/*.md` i `.dockerignore`), eftersom korpusen har en `.md`-källfil.

## Förväntade resultat

- 25 frågor: 12 `text`, 5 `table`, 4 `image-text`, 4 `ocr`. Profilen `cpu` ska ge 25/25.
- I profilen `mock` missar q06/q07 (mock-VLM:en ersätter den skannade PDF:ens text); `DOCMIRROR_EXPECT_MISSES=q06,q07`.
- Kodorden i `NEGATIVE_CODEWORDS` får aldrig finnas i `DST`.

## Uppgift → läs detta

| Uppgift | Läs |
|---|---|
| Vad varje korpusfil testar | [tests/fixtures/README.md#filer-i-korpusen](README.md#filer-i-korpusen) |
| Formatet på `questions.jsonl` | [tests/fixtures/README.md#questionsjsonl](README.md#questionsjsonl) |
| Determinism | [tests/fixtures/README.md#determinism](README.md#determinism) |
| Hur frågorna matchas | [0079](../../docs/beslut/0079-sok-och-sparbarhetstest.md) |
| Köra frågekontrollen mot ett `DST` | [docs/utveckling/bygg-och-test.md](../../docs/utveckling/bygg-och-test.md) |
