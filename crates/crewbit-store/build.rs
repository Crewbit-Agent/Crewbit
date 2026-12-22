// SQLx embeds migrations; additions must also invalidate incremental builds.
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
