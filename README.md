# explore-rast

A Rust application initialized with Cargo.

## Development

Install Rust and Cargo, then run these commands from the repository root:

```sh
cargo run          # Build and run the application
cargo build        # Build a debug binary
cargo test         # Run tests
cargo fmt --check  # Check formatting
cargo clippy -- -D warnings  # Check for lint warnings
```

Application code lives in `src/main.rs`. Dependencies and package settings are
defined in `Cargo.toml`. Keep `Cargo.lock` committed for reproducible builds.
