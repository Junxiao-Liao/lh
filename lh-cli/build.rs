use std::{
    env,
    io::{self, Write},
};

const COPY_MEMORY_SOURCE: &str = "native/copy_memory.c";

fn main() -> io::Result<()> {
    if target("ENV") == "musl" && target("ARCH") == "x86_64" {
        replace_slow_memory_copy_of_musl();
    }
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "cargo:rerun-if-changed={COPY_MEMORY_SOURCE}")?;
    writeln!(stdout, "cargo:rerun-if-changed=locales")
}

fn target(property: &str) -> String {
    env::var(format!("CARGO_CFG_TARGET_{property}")).unwrap_or_default()
}

fn replace_slow_memory_copy_of_musl() {
    cc::Build::new()
        .file(COPY_MEMORY_SOURCE)
        .opt_level(2)
        .flag("-fno-builtin")
        .flag_if_supported("-fno-tree-loop-distribute-patterns")
        .compile("copy_memory");
}
