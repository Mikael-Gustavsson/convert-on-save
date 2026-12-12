# Pipelinen (`convert`)

Syfte: hur en körning beslutar vad som konverteras, skrivs, försöks igen och tas bort. Varje punkt länkar till beslutet med alla detaljer.

## Vad som konverteras

- **Inkrementellt:** storlek + mtime (nanosekunder) är snabb väg; vid avvikelse jämförs SHA-256. Filer med mtime under 2 s före crawlningen kontrolleras alltid med hash ([0031](../../../docs/beslut/0031-inkrementell-korning.md), [0102](../../../docs/beslut/0102-review-11-mtime-nanosekunder.md)).
- `failed` försöks alltid igen, `unsupported` inte, utom `unsupported` utan `backend` när en konverterare blivit tillgänglig ([0046](../../../docs/beslut/0046-omkonverteringsregel.md)).
- **`needs_retry`** i `doc`-posten vid transportfel (tjänsten nås inte, tidsgräns, 502–504): dokumentet blir `partial` och konverteras om varje körning ([0096](../../../docs/beslut/0096-review-05-needs-retry.md)).
- `--force` skriver om alla `.md`; `--force-svg` innebär också omkonvertering av alla dokument ([0005](../../../docs/beslut/0005-force-och-converted-at.md), [0070](../../../docs/beslut/0070-svg-dedup-och-force-svg.md)).
- Källfiler över `max_file_size` blir `unsupported` ([0105](../../../docs/beslut/0105-review-14-storleksgranser.md)).

## Skrivning

- `pipeline::commit` skriver assets → `.md` → `doc`-post. Ett skrivfel är ett fel för den filen (`failed`, slutkod 2), inte för körningen ([0092](../../../docs/beslut/0092-review-01-skrivfel-md.md)).
- Bara journal- och indexfel (`IndexError::is_fatal`) avbryter körningen ([0093](../../../docs/beslut/0093-review-02-backslash-och-styrtecken.md)).
- `check_layout` avvisar överlappande `SRC`, `DST` och `state_dir` ([0094](../../../docs/beslut/0094-review-03-check-layout.md)). Reserverade namn kontrolleras efter `exclude` ([0106](../../../docs/beslut/0106-review-15-reserverade-namn.md)).
- Torrkörning ändrar ingenting ([0039](../../../docs/beslut/0039-torrkorning.md)).

## Borttagning

- Undantagna källor tas alltid bort; försvunna källor och assets utan referenser bara med `--prune` ([0034](../../../docs/beslut/0034-borttagning.md)).
- En fil som bara skiljer i skiftläge eller Unicode-form från en planerad `.md` skonas om det är samma fil ([0097](../../../docs/beslut/0097-review-06-borttagning-skiftlage.md)).
- Oläsbara kataloger skyddar sin utdata ([0099](../../../docs/beslut/0099-review-08-olasbara-kataloger.md)). I `watch` gäller dessutom spärren mot massborttagning ([0116](../../../docs/beslut/0116-massborttagningsparr.md)).

## Avbrott och slutkoder

- SIGTERM/SIGINT: inga nya filer, `shutdown_grace_secs` för pågående, kontrollpunkt, slutkod 130; testbart via `pipeline::run_until` ([0100](../../../docs/beslut/0100-review-09-sigterm.md)).
- Slutkoder 0/1/2 och sammanfattningsraden: [0038](../../../docs/beslut/0038-slutkoder-convert.md). Tider per dokument (`Summary::documents`): [0077](../../../docs/beslut/0077-evaluate-tider.md).
