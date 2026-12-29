<p align="center"><img src="assets/branding/bwliss-icon.svg" width="128" alt=""></p>
<h1 align="center">libglint</h1>
<p align="center">Material 3 Expressive UI for Bwliss and KitWM.</p>

<p align="center">
  <a href="https://github.com/bwliss/libglint/blob/main/Cargo.toml">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/version-v0.1.0.svg?variant=secondary&size=sm&mode=dark&logo=git">
      <img alt="Version" src="https://shieldcn.dev/badge/version-v0.1.0.svg?variant=secondary&size=sm&mode=light&logo=git">
    </picture>
  </a>
  <a href="https://github.com/bwliss/bwliss/actions/workflows/nightly.yml">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/github/bwliss/bwliss/ci.svg?workflow=nightly.yml&branch=main&variant=secondary&size=sm&mode=dark">
      <img alt="Nightly Releases" src="https://shieldcn.dev/github/bwliss/bwliss/ci.svg?workflow=nightly.yml&branch=main&variant=secondary&size=sm&mode=light">
    </picture>
  </a>
  <a href="LICENSE">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://shieldcn.dev/badge/license-Apache--2.0.svg?variant=secondary&size=sm&mode=dark&logo=lu:scale">
      <img alt="License" src="https://shieldcn.dev/badge/license-Apache--2.0.svg?variant=secondary&size=sm&mode=light&logo=lu:scale">
    </picture>
  </a>
</p>

Glint draws widgets, type, icons, and animated shapes into Wayland surfaces or offscreen images. The default `client` feature includes the shared-library loader. Build with `compositor` for Smithay/Vulkan integration.

With `libatomical` checked out next to this repo, run `cargo test --locked`. See [USAGE.md](USAGE.md) for the renderer and C ABI, and [NOTICE](NOTICE) for third-party code and assets.
