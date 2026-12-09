# Contributing to ZeroLog Native Music Player

Thank you for contributing to **ZeroLog Native Music Player** (`https://github.com/ZerologCH/native-music-player`).

## Core Rules

1. **Strict provider compliance:** Do not add unofficial stream extractors, scrapers, cookie capture, `yt-dlp`/`Piped`/InnerTube integrations, or ad-blocking/bypass code. Review [policy/PROVIDER_COMPLIANCE.md](policy/PROVIDER_COMPLIANCE.md) before modifying provider code.
2. **Zero Electron and zero telemetry:** Keep desktop and mobile clients native Rust without bundled browser engines or ZeroLog analytics.
3. **Benchmark policy:** Default benchmark scripts must only benchmark ZeroLog Music and synthetic workloads, never proprietary third-party client binaries without written permission.
4. **License:** All contributions are submitted under the [MIT License](LICENSE).
5. **AI assistance disclosure:** If AI tools materially assisted a pull request, disclose the tools used and how you tested the change.

## Running Tests Locally

```bash
cargo test --workspace --locked --exclude native-music-player-android
cd web && npm test
```

## Security Issues

Do not open public issues for security vulnerabilities; see [SECURITY.md](SECURITY.md) for confidential reporting.
