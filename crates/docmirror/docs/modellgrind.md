# Modellgrinden (`clients::gate`)

Syfte: hur `docmirror` väcker och söver `granite-vlm` och `svg-worker` (WP11.2). Beslut: [0120](../../../docs/beslut/0120-modellgrind-vllm-somn.md).

- `ModelGate::vlm(config)` och `ModelGate::svg(config)` ger `None` om tjänsten är avstängd eller `gate.backend = "none"`. `cli::services_and_gates` bygger dem och ger dem till `DoclingConverter::with_gate` (VLM-vägen) och `SvgProcessor::with_gate`.
- `ensure_ready().await` ger en `GateGuard`. Håll den under hela anropet; tjänsten söves inte medan någon guard lever. Ett fel ska bli `ConvertError::Unavailable` (VLM) eller `Failure::Transport` (SVG), alltså `needs_retry`.
- När sista guarden släpps startas en tomgångstimer (`tokio::spawn`). En ny guard under tiden räknar upp `generation`, och den gamla timern gör då ingenting.
- `sleep_now()` och `sleep_all()` används av `convert --sleep-after`.
- Basadressen är `vlm.url`/`svg.url` utan `/v1` (`root_url`).
- Tester: `src/clients/gate/tests.rs` (tidtagning, ingen sömn med pågående anrop), `src/images/vector/tests.rs` (`wp11_*`), `tests/gate.rs` (hela pipelinen, `needs_retry`) och `tests/vlm_live.rs::gpu_live_sleep` (`#[ignore]`, GPU). Mocken: `mock_openai::serve_with_events`, `MockConfig::start_asleep`, `wake_delay_ms`.
