# wsm — Windows Service Manager

A Rust-based command-line wrapper that runs arbitrary processes as Windows
services. Inspired by [WinSW](https://github.com/winsw/winsw) and
[NSSM](https://nssm.cc/) and aiming for 100% YAML-schema compatibility with
WinSW.

> **Status: pre-alpha.** Active scaffolding. Most subcommands are stubs that
> return "not yet implemented." See the design plan for the v1 roadmap.

## Building

```powershell
cargo build
cargo test
```

`cargo run -- --help` shows the (mostly stubbed) command surface.

## Documentation

- Design plan: `~/.claude/plans/i-d-like-to-brainstorm-shiny-sunset.md`.
- Service-config schema: [`schema/wsm-service.schema.json`](schema/wsm-service.schema.json). Wire it into your editor with:

  ```yaml
  # yaml-language-server: $schema=./schema/wsm-service.schema.json
  ```

## License

Apache-2.0. See [`LICENSE.md`](LICENSE.md).
