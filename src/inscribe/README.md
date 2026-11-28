# inscribe

- Automatically generates clear and consistent git commit messages using Claude AI. Analyzes staged changes and creates
  conventional commit messages. Supports credential storage in system credential managers (Keychain on macOS, Credential
  Manager on Windows, Secret Service on Linux). **Note: Currently only tested on macOS.**
- Usage: `inscribe` (requires staged changes), `inscribe -a` (stages all changes), `inscribe -d` (dry run),
  `inscribe --store-key` (save API key)
- To install: `cargo install --git https://github.com/timmattison/tools inscribe`
