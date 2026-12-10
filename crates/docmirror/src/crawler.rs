//! Crawlning av källträdet (`/src`).
//!
//! Går rekursivt igenom källträdet utan att följa symlänkar, hoppar över dolda filer
//! (om inte `include_hidden`), temporära kontorsfiler, `exclude`-mönster och kataloger
//! med markörfilen `.docmirror-ignore`. Källträdet läses bara, det skrivs aldrig.
//!
//! Implementeras i WP4.
