//! Prints the generated configuration reference (`docs/CONFIGURATION.md`).
fn main() {
    print!("{}", predifi_backend::config_docs::render_markdown());
}
