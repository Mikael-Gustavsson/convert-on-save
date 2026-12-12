# Textnormalisering (`text`)

Syfte: reglerna för hur extraherad text normaliseras innan den skrivs. Varje regel styrs av `[normalize]` i `config.toml`.

- Ordning: mjuka bindestreck, nollbreddstecken, ligaturer, NFC; för stycken, rubriker och listpunkter därefter blanktecken och avstavning. Hårda mellanslag lämnas (de skiljer siffergrupper som `2 500`).
- **Avstavning** slår ihop `doku- ment` → `dokument`, men inte före svenska hängande bindestreck (`för- och nackdelar`), före versal eller siffra, eller efter enbokstavsord (`e- post`).
- Tabellceller blir en rad; bildtext behåller sina rader.
- Text i HTML-kommentarer delas upp tills inget `--` finns kvar ([0103](../../../docs/beslut/0103-review-12-html-kommentarer.md)). Markörlik text skrivs som `&lt;!-- …` ([0104](../../../docs/beslut/0104-review-13-markorlik-text.md)).

Fullständig regel med undantagsorden: [0052](../../../docs/beslut/0052-textnormalisering.md).
