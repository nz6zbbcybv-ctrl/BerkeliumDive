# Contributing

```
cargo test --release                                                      # rules and lock
cargo test --release -p berkelium-host -- --ignored --nocapture           # a real model on made-up screens
cargo build --release && python3 bench/run.py                             # real apps; hands off the mouse
python3 app/mac/cloud/test/test.py                                        # online models, with stand-in companies
python3 app/mac/tools/test/test.py                                        # connectors, with stand-in servers
./scripts/snapshots.sh                                                    # draws every state of the window
```

| Folder | What it holds |
|---|---|
| `crates/core` | Every decision: the loop, the rules, the prompt. No system calls |
| `crates/lock` | The network lock |
| `crates/mac` | Reading and operating Mac apps |
| `crates/brain` | The model process |
| `crates/host` | Starts the others. The command line, and the pipe a window talks to |
| `app/mac` | The Mac window |

Three rules:

1. Nothing may use the network, except `app/mac/voice/main.swift`, `app/mac/cloud` and `app/mac/tools`, which stay off until the person turns them on. No telemetry, ever.
2. A change that lets something happen without asking needs a test showing why it is safe.
3. Report benchmark failures along with the passes.

**Most wanted:** a `Desktop` for Windows (UI Automation) or Linux (AT-SPI), and a network lock for Windows. Implement the trait in `crates/core/src/agent.rs` and the rest works unchanged.

By contributing you agree that your work is licensed under the project's licence, and that the author may also offer it under a commercial licence. Please follow the [code of conduct](CODE_OF_CONDUCT.md).
