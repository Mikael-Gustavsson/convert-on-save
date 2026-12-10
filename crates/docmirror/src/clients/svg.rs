//! Klient mot `svg-worker` (Unlimited-SVG bakom vLLM:s OpenAI-kompatibla API).
//!
//! Förbehandlar bilden, skickar `<image> SVG:` via `chat.completions` och extraherar
//! första `<svg>…</svg>` ur svaret.
//!
//! Implementeras i WP7.
