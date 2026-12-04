fn main() {
    // sqlx::migrate! embeds migration files into the server. Cargo must rerun the
    // macro when a new file appears, even if none of the previously embedded
    // files or Rust sources changed.
    println!("cargo:rerun-if-changed=migrations");
}
