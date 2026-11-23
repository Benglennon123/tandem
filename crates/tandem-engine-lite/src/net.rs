//! Network layer for the light engine.
//!
//! Plan: an HTTP client (hyper or reqwest) that reads and writes cookies through
//! `tandem_session::SessionStore`, so a login in one engine is visible to the other.
//! Nothing here yet.
