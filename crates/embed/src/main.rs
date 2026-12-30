//! Starts [`veyvox_embed_engine`]. On Windows `bootstrap.exe` of CEF does it instead.

fn main() {
    std::process::exit(veyvox_embed_engine::start());
}
