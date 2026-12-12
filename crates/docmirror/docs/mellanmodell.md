# Mellanmodellen (`model`)

Syfte: `ConvertedDocument`, som alla konverterare ger och som `writer` skriver.

- Block, lägen och bilder per dokument. Bildblocket är `Block::Image(ImageBlock)`, så att bilder kan itereras och skickas vidare till bildflödet.
- `ProcessedImage` har `asset: Option<AssetRecord>` och `link_target_path: Option<String>`; överhoppade och misslyckade bilder saknar asset och skrivs som `image-skipped`/`image-failed`-kommentarer ([0036](../../../docs/beslut/0036-bilder-som-inte-lagras.md)).
- `model::Route` har `Unsupported`, som blir `route: null` i index och frontmatter.
- `model::Classification` (klass och konfidens från Docling) används av bildklassificeringen ([0064](../../../docs/beslut/0064-bildklassificering.md)).
- Mappningen från DoclingDocument: [crates/docmirror/docs/docling-klient.md](docling-klient.md).

Beslut: [0029](../../../docs/beslut/0029-mellanmodell.md), [0028](../../../docs/beslut/0028-wp4-crates-och-boxfuture.md) (traits returnerar `BoxFuture`).
