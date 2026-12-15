# LingoPlay AI 2.1.3

Corresponding desktop source under AGPL-3.0. See LICENSE and NOTICE.md.
Clone this branch or tag with --recurse-submodules. Install Rust stable, Node.js and the Tauri 2 prerequisites for your platform. Set these public build environment variables:

```yaml
  LINGOPLAY_RELEASE_CATALOG_PUBLIC_KEY: "1cKelJYzpp2ZiH9NvFox1Ys7UgI0+lGfbIzVfak/JFI="
  LINGOPLAY_RELEASE_PACK_PUBLIC_KEY: "2sAKPLBDZuFtVGrMHJTYkYTMo/XQWRX/g0SE86GvceQ="
```

In lingoplay-ai-core run cargo test --workspace --locked. In src-tauri run npx @tauri-apps/cli@2 build --target x86_64-pc-windows-msvc on Windows or build --target universal-apple-darwin on macOS with both Apple targets installed. See .github/workflows/release.yml for exact commands. Translation content is delivered separately.
