# Test fixtures (TEST ONLY)

`test-cert.pem` / `test-key.pem` are a self-signed certificate for `localhost` and `127.0.0.1`,
used only by `tests/https.rs` through `Net::extra_roots`. They are never trusted by the product:
release builds use the Mozilla root bundle (`webpki-roots`) only.
